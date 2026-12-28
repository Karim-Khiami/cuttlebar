//! What Windows looks like right now: theme, effects, wallpaper and clock.

use std::path::PathBuf;
use std::thread;

use bar_core::bar::ClockText;
use bar_core::color::{Color, DEFAULT_ACCENT, accent_of};
use bar_core::date::Date;
use bar_core::state::{Event, Look};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx,
    LOCALE_IFIRSTDAYOFWEEK, TIME_NOSECONDS,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, w};

use crate::com::Com;
use crate::window::Notifier;
use crate::{log, picture};

/// The user's choices in the Windows settings. What can't be read is assumed to
/// be the Windows default. The accent isn't filled in, because that takes longer.
pub fn effects() -> Look {
    let settings = UISettings::new();
    let settings = settings.as_ref().ok();
    let background = settings.and_then(|s| s.GetColorValue(UIColorType::Background).ok());
    Look {
        dark: background.is_none_or(|c| u32::from(c.R) + u32::from(c.G) + u32::from(c.B) < 384),
        animations: settings.and_then(|s| s.AnimationsEnabled().ok()).unwrap_or(true),
        transparency: settings.and_then(|s| s.AdvancedEffectsEnabled().ok()).unwrap_or(true),
        accent: DEFAULT_ACCENT,
    }
}

/// Reads everything again on a thread of its own and sends it.
pub fn read(notifier: Notifier) {
    thread::spawn(move || match Com::start() {
        Ok(_com) => notifier.send(Event::Look(Look { accent: accent(), ..effects() })),
        Err(why) => log::write(&why),
    });
}

/// The wallpaper's file. There is none with a plain color as background.
pub fn wallpaper() -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // SAFETY: the buffer is valid for writing, and its length is passed along.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buffer.len() as u32,
            Some(buffer.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    let path = PathBuf::from(text(&buffer));
    path.is_file().then_some(path)
}

/// Reads the whole wallpaper, so call it on a worker thread.
pub fn accent() -> Color {
    let small = wallpaper().and_then(|file| picture::load_filling(&file, 64, 64).ok());
    let Some(small) = small else { return DEFAULT_ACCENT };
    let pixels: Vec<[u8; 3]> = small.pixels.chunks(4).map(|p| [p[2], p[1], p[0]]).collect();
    accent_of(&pixels)
}

/// Time and date the way the user's region writes them.
pub fn clock() -> ClockText {
    let (mut time, mut date) = ([0u16; 64], [0u16; 64]);
    // SAFETY: the buffers are valid for writing. `None` means now, and an empty
    // locale name means the user's own.
    unsafe {
        GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut time));
        GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            None,
            w!("ddd d MMM"),
            Some(&mut date),
            PCWSTR::null(),
        );
    }
    // SAFETY: only reads the clock.
    let now = unsafe { GetLocalTime() };
    ClockText {
        time: text(&time),
        date: text(&date),
        today: Date::new(i32::from(now.wYear), now.wMonth as u8, now.wDay as u8),
        first_weekday: first_weekday(),
    }
}

/// When something happened, in short: the time if it was today, else the day.
/// `ticks` count from 1601 in steps of 100 nanoseconds, in UTC.
pub fn moment(ticks: i64) -> Option<String> {
    let ticks = u64::try_from(ticks).ok()?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut answer = [0u16; 64];
    // SAFETY: the structures and the buffer are valid for writing. `None` means
    // the user's time zone, and an empty name the user's region.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
        let now = GetLocalTime();
        if (local.wYear, local.wMonth, local.wDay) == (now.wYear, now.wMonth, now.wDay) {
            let (own, short) = (PCWSTR::null(), TIME_NOSECONDS);
            GetTimeFormatEx(own, short, Some(&local), PCWSTR::null(), Some(&mut answer));
        } else {
            let (own, flags) = (PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0));
            let calendar = PCWSTR::null();
            GetDateFormatEx(own, flags, Some(&local), w!("d MMM"), Some(&mut answer), calendar);
        }
    }
    Some(text(&answer))
}

/// 0 is Monday, both here and in the answer from Windows.
fn first_weekday() -> u8 {
    let mut answer = [0u16; 8];
    // SAFETY: the buffer is valid for writing, and an empty name means the
    // user's own region.
    unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut answer)) };
    text(&answer).parse().ok().filter(|d| *d < 7).unwrap_or(0)
}

/// Up to the first zero.
pub(crate) fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
