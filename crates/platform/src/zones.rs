//! The local time in other places, with the time zones that Windows has.

use std::collections::HashMap;

use bar_core::cities::Local;
use bar_core::date::Date;
use windows::Win32::Foundation::{ERROR_SUCCESS, SYSTEMTIME};
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, GetDynamicTimeZoneInformation,
    SystemTimeToTzSpecificLocalTimeEx,
};
use windows::core::PCWSTR;

use crate::look::text;

/// Remembers the zones that were asked for. Windows reads them from the
/// registry, one after another.
#[derive(Default)]
pub struct Zones(HashMap<String, Option<DYNAMIC_TIME_ZONE_INFORMATION>>);

impl Zones {
    /// An empty name is the PC's own zone.
    pub fn read(&mut self, names: &[String]) -> Vec<Option<Local>> {
        // SAFETY: only reads the clock.
        let now = unsafe { GetSystemTime() };
        let mut times = Vec::new();
        for name in names {
            let zone = match name.as_str() {
                // The user can change it at any time.
                "" => own(),
                name => *self.0.entry(name.into()).or_insert_with(|| find(name)),
            };
            times.push(zone.and_then(|zone| local(&zone, &now)));
        }
        times
    }
}

fn own() -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: `zone` is valid for writing. The largest number means an error.
    let known = unsafe { GetDynamicTimeZoneInformation(&mut zone) } != u32::MAX;
    known.then_some(zone)
}

fn find(name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    (0..).find_map(|index| {
        // SAFETY: `zone` is valid for writing. After the last one comes an error.
        let more = unsafe { EnumDynamicTimeZoneInformation(index, &mut zone) } == ERROR_SUCCESS.0;
        match more {
            false => Some(None),
            true => (text(&zone.TimeZoneKeyName) == name).then_some(Some(zone)),
        }
    })?
}

fn local(zone: &DYNAMIC_TIME_ZONE_INFORMATION, utc: &SYSTEMTIME) -> Option<Local> {
    let mut there = SYSTEMTIME::default();
    let mut time = [0u16; 64];
    // SAFETY: the structures and the buffer are valid. An empty name is the
    // user's own region.
    unsafe {
        SystemTimeToTzSpecificLocalTimeEx(Some(zone), utc, &mut there).ok()?;
        let own = PCWSTR::null();
        GetTimeFormatEx(own, TIME_NOSECONDS, Some(&there), PCWSTR::null(), Some(&mut time));
    }
    let date = |t: &SYSTEMTIME| Date::new(t.wYear.into(), t.wMonth as u8, t.wDay as u8);
    let minutes = |t: &SYSTEMTIME| i64::from(t.wHour) * 60 + i64::from(t.wMinute);
    let days = date(&there).number() - date(utc).number();
    Some(Local {
        zone: text(&zone.TimeZoneKeyName),
        time: text(&time),
        date: date(&there),
        minutes: minutes(&there) as u16,
        offset: (days * 1440 + minutes(&there) - minutes(utc)) as i32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bar_core::cities::CITIES;

    #[test]
    fn windows_knows_the_zone_of_every_city() {
        let mut zones = Zones::default();
        for city in CITIES {
            let times = zones.read(&[city.zone.into()]);
            let local = times[0].as_ref().unwrap_or_else(|| panic!("{city:?}"));
            assert_eq!(local.zone, city.zone);
            assert!(!local.time.is_empty());
            // Its clock can't be far from where the sun is.
            let by_sun = city.place.1 * 4.0;
            assert!((f64::from(local.offset) - by_sun).abs() <= 200.0, "{city:?} {local:?}");
        }
        let times = zones.read(&[String::new(), "No such zone".into()]);
        assert!(times[0].is_some() && times[1].is_none());
    }
}
