//! A window that nobody sees and that has the keyboard focus while Start is
//! open. The bar's own windows never take the focus.
//!
//! Windows decides which program may take the focus. After a click on the bar it
//! allows it. If it refuses, a registered hotkey is the second try, because a
//! program that gets a hotkey may come to the front. If that fails too, Start
//! closes again, so nothing that you type lands in the wrong window unnoticed.

use std::cell::Cell;

use bar_core::keyboard::{Key, code};
use bar_core::state::Event;
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, HOT_KEY_MODIFIERS, RegisterHotKey, SetFocus, UnregisterHotKey, VK_CONTROL, VK_F24,
    VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetLastActivePopup,
    HWND_TOPMOST, IsWindow, KillTimer, LWA_ALPHA, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
    WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_HOTKEY, WM_KEYDOWN, WM_SYSCHAR, WM_SYSKEYDOWN, WM_TIMER,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::window::{class, push};
use crate::{HWND, Result, clipboard, hook, log};

const HOTKEY: i32 = 7;
const TIMER: usize = 1;
/// How long the second try may take, in milliseconds.
const PATIENCE: u32 = 250;

thread_local! {
    /// We want the focus right now.
    static OPEN: Cell<bool> = const { Cell::new(false) };
    /// The first half of a character that needs two units, such as an emoji.
    static HALF: Cell<u16> = const { Cell::new(0) };
}

pub struct Keys {
    window: HWND,
    before: HWND,
}

impl Keys {
    pub fn create() -> Result<Self> {
        let name = class("Keys", Some(procedure))?;
        // SAFETY: the class exists, and the name lives through the call.
        let window = unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                PCWSTR(name.as_ptr()),
                PCWSTR(name.as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .map_err(|e| format!("window for the keys: {e}"))?;
            SetLayeredWindowAttributes(window, COLORREF(0), 0, LWA_ALPHA)
                .map_err(|e| format!("hiding it: {e}"))?;
            window
        };
        Ok(Self { window, before: HWND::default() })
    }

    /// Takes the focus. The answer comes as `KeysReady` or `KeysLost`.
    /// The place is where helpers for other languages show their window.
    pub fn open(&mut self, x: i32, y: i32) {
        // SAFETY: the window belongs to this thread, and the other calls only
        // use plain values.
        unsafe {
            self.before = GetForegroundWindow();
            OPEN.set(true);
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, 1, 1, how);
            if take_focus(self.window) {
                return;
            }
            log::write("Windows didn't give Start the focus, trying the hotkey");
            let plain = HOT_KEY_MODIFIERS(0);
            if RegisterHotKey(Some(self.window), HOTKEY, plain, VK_F24.0.into()).is_ok() {
                hook::tap(VK_F24);
            }
            SetTimer(Some(self.window), TIMER, PATIENCE, None);
        }
    }

    /// This window gets the focus from `close`, and not the one from before.
    pub fn hand_over(&mut self, window: isize) {
        // SAFETY: works for any window number. An app that shows a question
        // wants the focus there.
        self.before = unsafe { GetLastActivePopup(HWND(window as *mut _)) };
    }

    /// Gives the focus back to the window that had it.
    pub fn close(&mut self) {
        if !OPEN.replace(false) {
            return;
        }
        // SAFETY: the window belongs to this thread. `before` may be gone, and
        // then Windows picks the next window.
        unsafe {
            stop_waiting(self.window);
            if GetForegroundWindow() == self.window && IsWindow(Some(self.before)).as_bool() {
                let _ = SetForegroundWindow(self.before);
            }
            let _ = ShowWindow(self.window, SW_HIDE);
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.close();
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// True if the focus really is here now.
fn take_focus(window: HWND) -> bool {
    // SAFETY: the window belongs to this thread.
    unsafe {
        let _ = SetForegroundWindow(window);
        let good = GetForegroundWindow() == window;
        if good {
            let _ = SetFocus(Some(window));
            push(Event::KeysReady);
        }
        good
    }
}

fn stop_waiting(window: HWND) {
    // SAFETY: the window belongs to this thread. Both calls may find nothing.
    unsafe {
        let _ = KillTimer(Some(window), TIMER);
        let _ = UnregisterHotKey(Some(window), HOTKEY);
    }
}

fn is_down(key: i32) -> bool {
    // SAFETY: reads the state of this thread's keyboard.
    unsafe { GetKeyState(key) < 0 }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CHAR => typed(wparam.0 as u16),
        WM_KEYDOWN => {
            // AltGr counts as Ctrl and Alt, but it only types a letter.
            let ctrl = is_down(VK_CONTROL.0.into()) && !is_down(VK_MENU.0.into());
            let shift = is_down(VK_SHIFT.0.into());
            let key = wparam.0 as u32;
            if let Some(key) = Key::from_code(key, shift, ctrl) {
                push(Event::Key(key));
            } else if ctrl && key == u32::from(b'V') {
                push(Event::Typed(clipboard::text().unwrap_or_default()));
            }
        }
        // Alt+F4 closes Start, not the hidden window.
        WM_SYSKEYDOWN if wparam.0 as u32 == code::F4 => push(Event::KeysLost),
        // Without this, Alt with a letter makes a noise.
        WM_SYSCHAR => {}
        WM_ACTIVATE => {
            if wparam.0 as u32 & 0xFFFF == WA_INACTIVE && OPEN.get() {
                push(Event::KeysLost);
            }
        }
        WM_HOTKEY => {
            if take_focus(window) {
                stop_waiting(window);
            }
        }
        WM_TIMER => {
            stop_waiting(window);
            // SAFETY: only asks which window is in front.
            if OPEN.get() && unsafe { GetForegroundWindow() } != window {
                log::write("Start didn't get the focus, so it closes");
                push(Event::KeysLost);
            }
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn typed(unit: u16) {
    if (0xD800..0xDC00).contains(&unit) {
        return HALF.set(unit);
    }
    let units = [HALF.replace(0), unit];
    let units = if units[0] == 0 { &units[1..] } else { &units[..] };
    let text = String::from_utf16_lossy(units);
    // Enter, Tab and Ctrl with a letter arrive as keys.
    if !text.chars().any(char::is_control) {
        push(Event::Typed(text));
    }
}
