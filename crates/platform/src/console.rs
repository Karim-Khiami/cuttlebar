//! The program has no console of its own, so it borrows the one it was started from.

use bar_core::app::APP_NAME;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDNO, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_YESNO,
    MB_YESNOCANCEL, MessageBoxW,
};
use windows::core::PCWSTR;

use crate::wide;

/// Makes `println!` reach the terminal. Output that is already redirected into
/// a file or pipe stays that way. `false` when there is nowhere to print to,
/// for example after a double-click.
pub fn attach() -> bool {
    // SAFETY: both calls only take constants.
    unsafe {
        let redirected = GetStdHandle(STD_OUTPUT_HANDLE)
            .is_ok_and(|handle| !handle.is_invalid() && !handle.0.is_null());
        redirected || AttachConsole(ATTACH_PARENT_PROCESS).is_ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// Also when the window was closed.
    Cancel,
}

/// Asks someone who started the program without a terminal. Enter means No, so a
/// key that was meant for another window starts nothing.
pub fn ask(text: &str, can_cancel: bool) -> Answer {
    let (text, title) = (wide(text), wide(APP_NAME));
    let buttons = if can_cancel { MB_YESNOCANCEL } else { MB_YESNO };
    let style = buttons | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND;
    // SAFETY: both strings end with a zero and live through the call.
    let answer = unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), style) };
    match answer {
        IDYES => Answer::Yes,
        IDNO => Answer::No,
        _ => Answer::Cancel,
    }
}

/// Shows a problem to someone who started the program without a terminal.
pub fn message_box(text: &str) {
    let (text, title) = (wide(text), wide(APP_NAME));
    // SAFETY: both strings end with a zero and live through the call.
    unsafe {
        MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONWARNING)
    };
}
