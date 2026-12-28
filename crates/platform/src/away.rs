//! Is somebody using the PC?

use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Whole minutes since the last key or the last move of the mouse. `None` while
/// the PC is locked or asks for an administrator, because then a program can't
/// be sure that its windows come up.
pub fn idle_minutes() -> Option<u32> {
    // SAFETY: plain values in. The desktop is closed again right away. A normal
    // program may not open the one with the lock screen, and that is the answer.
    unsafe {
        let desktop =
            OpenInputDesktop(DESKTOP_CONTROL_FLAGS::default(), false, DESKTOP_READOBJECTS).ok()?;
        let _ = CloseDesktop(desktop);
    }
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the structure has its size and is valid for writing.
    unsafe { GetLastInputInfo(&mut last) }.as_bool().then(|| {
        // SAFETY: takes nothing. Both numbers start again at zero after 49 days.
        unsafe { GetTickCount() }.wrapping_sub(last.dwTime) / 60_000
    })
}
