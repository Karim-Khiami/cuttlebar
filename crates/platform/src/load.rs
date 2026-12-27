//! How busy the PC is. Windows sends no event for this, so it is asked once a
//! second, and only while the numbers are on the screen.

use std::time::Instant;

use bar_core::pill::Load;
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
use windows::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry2, MIB_IF_ROW2};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

struct Sample {
    at: Instant,
    /// Processor time in units of 100 nanoseconds, over all cores.
    idle: u64,
    all: u64,
    /// The connection, and the bytes that came in over it.
    network: Option<(u32, u64)>,
}

/// Compares now with the last question.
#[derive(Default)]
pub struct Meter {
    last: Option<Sample>,
}

impl Meter {
    pub fn read(&mut self) -> Load {
        let now = Sample::take();
        let last = self.last.replace(now);
        let memory = memory();
        let (Some(last), Some(now)) = (last, &self.last) else {
            return Load { memory, ..Default::default() };
        };
        let all = now.all.saturating_sub(last.all);
        let idle = now.idle.saturating_sub(last.idle).min(all);
        let processor = ((all - idle) * 100 + all / 2).checked_div(all).unwrap_or(0);
        let seconds = now.at.duration_since(last.at).as_secs_f64();
        let down = match (last.network, now.network) {
            (Some((before, old)), Some((after, new))) if before == after && seconds > 0.05 => {
                (new.saturating_sub(old) as f64 / seconds) as u64
            }
            _ => 0,
        };
        Load { processor: processor as u8, memory, down }
    }
}

impl Sample {
    fn take() -> Self {
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        // SAFETY: all three are valid for writing.
        let read =
            unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok();
        let number = |t: FILETIME| {
            let whole = u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
            if read { whole } else { 0 }
        };
        Self {
            at: Instant::now(),
            idle: number(idle),
            // Windows counts idle time as part of the kernel's.
            all: number(kernel) + number(user),
            network: received(),
        }
    }
}

fn memory() -> u8 {
    let mut status =
        MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `status` is valid for writing and knows its size.
    let read = unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok();
    if read { status.dwMemoryLoad.min(100) as u8 } else { 0 }
}

/// The connection that leads to the internet, and what came in over it.
fn received() -> Option<(u32, u64)> {
    /// Any address outside works. Windows only looks into its own table, and
    /// nothing is sent.
    const OUTSIDE: u32 = u32::from_ne_bytes([192, 0, 2, 1]);
    let mut index = 0;
    // SAFETY: `index` is valid for writing.
    if unsafe { GetBestInterface(OUTSIDE, &mut index) } != ERROR_SUCCESS.0 {
        return None;
    }
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    // SAFETY: `row` is valid for writing, and the index says which one is meant.
    let read = unsafe { GetIfEntry2(&mut row) };
    (read == ERROR_SUCCESS).then_some((index, row.InOctets))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_core_shows() {
        let mut meter = Meter::default();
        let first = meter.read();
        assert!((1..=100).contains(&first.memory));
        let start = Instant::now();
        while start.elapsed().as_millis() < 300 {
            std::hint::spin_loop();
        }
        let load = meter.read();
        assert!((1..=100).contains(&load.processor), "{load:?}");
    }
}
