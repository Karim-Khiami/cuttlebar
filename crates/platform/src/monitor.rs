//! Monitors, their free area and their scaling.

use bar_core::layout::PixelRect;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub whole: PixelRect,
    /// Without the space reserved by taskbars and docks.
    pub work: PixelRect,
    pub dpi: u32,
    pub primary: bool,
}

fn rect(r: RECT) -> PixelRect {
    PixelRect { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top }
}

pub fn all() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: Windows calls `collect` only during this call, and passes back the
    // pointer to `handles`, which is not used in any other way meanwhile.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut handles as *mut Vec<HMONITOR> as isize),
        );
    }
    handles.into_iter().filter_map(describe).collect()
}

pub fn primary() -> Option<Monitor> {
    let monitors = all();
    monitors.iter().find(|m| m.primary).or(monitors.first()).copied()
}

/// The scaling of the monitor with most of this window on it.
pub(crate) fn dpi_of(window: HWND) -> u32 {
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: works for any window, and the numbers are valid for writing.
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    dpi
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the pointer that `all` passed in, and it is still valid.
    unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

fn describe(monitor: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: `info` has its size filled in, and the numbers are valid for writing.
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None; // Unplugged in this moment.
        }
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    Some(Monitor {
        whole: rect(info.rcMonitor),
        work: rect(info.rcWork),
        dpi,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}
