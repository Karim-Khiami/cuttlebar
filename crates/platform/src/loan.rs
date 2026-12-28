//! Borrows the keyboard focus from a program with administrator rights.
//!
//! Windows hides the keys of such a program, like Task Manager, from the hook.
//! It still tells about a registered hotkey, and Win itself can be one. A program
//! that gets its hotkey may also take the focus. So the moment Win goes down, an
//! invisible window takes it, and the hook hears what follows. If that is a
//! shortcut of Windows, the program gets the focus back before Windows hears of
//! the key. `bar_core::keyboard` decides that.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};

use bar_core::keyboard::code;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_NOREPEAT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, HWND_TOPMOST, IsWindow,
    KillTimer, LWA_ALPHA, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, WM_TIMER,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::window::class;
use crate::{Result, log};

const TIMER: usize = 1;
/// After this time nobody else wants the focus, in milliseconds.
const PATIENCE: u32 = 600;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The window that the focus is borrowed from.
static LENDER: AtomicIsize = AtomicIsize::new(0);

/// The window in front, or the lender if the focus is only borrowed.
pub(crate) fn behind() -> HWND {
    // SAFETY: only asks for a number.
    let front = unsafe { GetForegroundWindow() };
    if is_ours(front) { HWND(LENDER.load(Ordering::Acquire) as *mut _) } else { front }
}

fn is_ours(window: HWND) -> bool {
    !window.is_invalid() && window.0 as isize == WINDOW.load(Ordering::Acquire)
}

/// Belongs to the thread of the keyboard hook.
pub(crate) struct Loan {
    window: HWND,
    listening: Cell<bool>,
}

impl Loan {
    pub fn create() -> Result<Self> {
        let name = class("Loan", Some(procedure))?;
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        let name = PCWSTR(name.as_ptr());
        // SAFETY: the class exists, and the name lives through the calls.
        let window = unsafe {
            let window =
                CreateWindowExW(style, name, name, WS_POPUP, 0, 0, 1, 1, None, None, None, None)
                    .map_err(|e| format!("window for the loan: {e}"))?;
            SetLayeredWindowAttributes(window, COLORREF(0), 0, LWA_ALPHA)
                .map_err(|e| format!("hiding it: {e}"))?;
            window
        };
        WINDOW.store(window.0 as isize, Ordering::Release);
        Ok(Self { window, listening: Cell::new(false) })
    }

    /// Makes Win a hotkey, but only while the hook is deaf. A hotkey takes the
    /// key away from the program in front.
    pub fn listen(&self, on: bool) {
        if self.listening.replace(on) == on {
            return;
        }
        for key in [code::LEFT_WIN, code::RIGHT_WIN] {
            // SAFETY: plain numbers, and the window belongs to this thread. The
            // number of the key is also the number of its hotkey.
            let done = unsafe {
                match on {
                    true => {
                        RegisterHotKey(Some(self.window), key as i32, MOD_WIN | MOD_NOREPEAT, key)
                    }
                    false => UnregisterHotKey(Some(self.window), key as i32),
                }
            };
            if let Err(why) = done {
                log::write(&format!("Win as a hotkey ({key:#x}, {on}): {why}"));
            }
        }
    }

    /// Takes the focus. `false` if Windows refuses, or if this wasn't Win alone.
    pub fn take(&self, win: u32) -> bool {
        // SAFETY: the window belongs to this thread, and the other calls only
        // use plain values.
        unsafe {
            let lender = GetForegroundWindow();
            if !is_ours(lender) {
                LENDER.store(lender.0 as isize, Ordering::Release);
            }
            let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
            let _ = SetForegroundWindow(self.window);
            if GetForegroundWindow() != self.window {
                log::write("Windows didn't lend the focus");
                let _ = ShowWindow(self.window, SW_HIDE);
                return false;
            }
        }
        // The hook was deaf until now, so ask what happened in the meantime.
        // SAFETY: only reads the state of a key.
        let is_down = |key: i32| unsafe { GetAsyncKeyState(key) } < 0;
        let others = (1..0xFF).filter(|key| *key != win as i32);
        if is_down(win as i32) && !others.into_iter().any(is_down) {
            return true;
        }
        self.give_back();
        false
    }

    /// The lender gets the focus again, unless somebody else has it by now.
    pub fn give_back(&self) {
        give_back(self.window);
    }

    /// Something of Cuttlebar takes the focus over. If nothing does, it goes back.
    pub fn pass_on(&self) {
        // SAFETY: the window belongs to this thread.
        unsafe { SetTimer(Some(self.window), TIMER, PATIENCE, None) };
    }
}

impl Drop for Loan {
    fn drop(&mut self) {
        self.listen(false);
        self.give_back();
        WINDOW.store(0, Ordering::Release);
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

fn give_back(window: HWND) {
    // SAFETY: the window belongs to this thread. The lender may be gone, and then
    // Windows picks the next window.
    unsafe {
        let _ = KillTimer(Some(window), TIMER);
        let lender = HWND(LENDER.load(Ordering::Acquire) as *mut _);
        if GetForegroundWindow() == window && IsWindow(Some(lender)).as_bool() {
            let _ = SetForegroundWindow(lender);
        }
        let _ = ShowWindow(window, SW_HIDE);
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_TIMER {
        give_back(window);
        return LRESULT(0);
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
