//! The window for the widgets. It lies right above the desktop and below
//! everything else, and every click goes through it.

use bar_core::layout::PixelRect;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GW_HWNDPREV, GetWindow, HWND_BOTTOM, HWND_TOP, SW_HIDE, SW_SHOWNA,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos, ShowWindow,
};

use crate::{Result, overlay};

pub struct Desk {
    window: HWND,
    shown: bool,
}

impl Desk {
    pub fn create(monitor: PixelRect) -> Result<Self> {
        Ok(Self { window: overlay::glass("Desk", false, monitor)?, shown: false })
    }

    /// The window to draw into.
    pub fn glass(&self) -> HWND {
        self.window
    }

    pub fn show(&mut self, on: bool) {
        if std::mem::replace(&mut self.shown, on) == on {
            return;
        }
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ShowWindow(self.window, if on { SW_SHOWNA } else { SW_HIDE }) };
        self.lay(None);
    }

    /// Win+D brings the desktop in front of all windows, and the widgets have to
    /// come along. `desktop` is its window while it is in front.
    pub fn lay(&self, desktop: Option<isize>) {
        // SAFETY: asking for the neighbor works with any window number, and only
        // our own window is moved.
        unsafe {
            let above = match desktop {
                Some(desktop) => {
                    let next = GetWindow(HWND(desktop as *mut _), GW_HWNDPREV);
                    match next {
                        // It is there already.
                        Ok(next) if next == self.window => return,
                        Ok(next) => next,
                        Err(_) => HWND_TOP,
                    }
                }
                None => HWND_BOTTOM,
            };
            let keep = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(self.window, Some(above), 0, 0, 0, 0, keep);
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}
