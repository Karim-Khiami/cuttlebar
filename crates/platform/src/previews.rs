//! Live pictures of other windows. Windows draws them itself (DWM thumbnails),
//! so they cost us nothing, and we never see what is in them.
//!
//! They need a window of ours as their place. It lies above the glass, shows
//! nothing else and lets every click through.

use std::cell::RefCell;

use bar_core::layout::PixelRect;
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, HWND_TOPMOST, KillTimer, LWA_ALPHA, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, WM_TIMER,
    WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use crate::{HWND, Result, log, overlay};

const TIMER: usize = 1;
const STEP_MS: u32 = 15;
/// The panel needs a moment to arrive. Then the pictures appear quickly.
const DELAY_MS: u32 = 75;
const FADE_MS: u32 = 105;

struct Shown {
    window: isize,
    rect: PixelRect,
    /// Windows' number for the picture.
    id: isize,
    /// Milliseconds since it got this place.
    age: u32,
}

thread_local! {
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
}

pub struct Previews {
    window: HWND,
    monitor: PixelRect,
}

impl Previews {
    pub fn create() -> Result<Self> {
        let how = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
        let window = overlay::window("Previews", how, PixelRect::default(), Some(procedure))?;
        // SAFETY: the window belongs to this thread.
        unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) }
            .map_err(|e| format!("click-through: {e}"))?;
        Ok(Self { window, monitor: PixelRect::default() })
    }

    /// `wanted` has windows and their places, in pixels from the monitor's corner.
    pub fn set(&mut self, monitor: PixelRect, wanted: &[(isize, PixelRect)]) {
        SHOWN.with_borrow_mut(|shown| {
            let same = shown.iter().map(|s| (s.window, s.rect)).eq(wanted.iter().copied());
            if same && self.monitor == monitor {
                return;
            }
            let mut old = std::mem::take(shown);
            for (window, rect) in wanted {
                let known = old.iter().position(|s| s.window == *window);
                let found = known.map(|index| old.swap_remove(index));
                match found.map_or_else(|| self.register(*window, *rect), Some) {
                    Some(new) if new.rect == *rect => shown.push(new),
                    Some(new) => shown.push(Shown { rect: *rect, age: 0, ..new }),
                    None => {}
                }
            }
            for gone in old {
                // SAFETY: the number came from DwmRegisterThumbnail and is used
                // for the last time.
                let _ = unsafe { DwmUnregisterThumbnail(gone.id) };
            }
            // SAFETY: the window belongs to this thread.
            unsafe {
                if shown.is_empty() {
                    let _ = KillTimer(Some(self.window), TIMER);
                    let _ = ShowWindow(self.window, SW_HIDE);
                    return;
                }
                self.monitor = monitor;
                let (x, y, w, h) = (monitor.x, monitor.y, monitor.width, monitor.height);
                let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, how);
                SetTimer(Some(self.window), TIMER, STEP_MS, None);
            }
            shown.iter().for_each(place);
        });
    }

    fn register(&self, window: isize, rect: PixelRect) -> Option<Shown> {
        // SAFETY: the first window is ours. The other one may be gone, and then
        // the call fails.
        match unsafe { DwmRegisterThumbnail(self.window, HWND(window as *mut _)) } {
            Ok(id) => Some(Shown { window, rect, id, age: 0 }),
            Err(e) => {
                log::write(&format!("no live picture of a window: {e}"));
                None
            }
        }
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        self.set(PixelRect::default(), &[]);
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

fn place(shown: &Shown) {
    let opacity = shown.age.saturating_sub(DELAY_MS) * 255 / FADE_MS;
    // SAFETY: the number belongs to a registered picture, and the structure
    // lives through the call.
    unsafe {
        let Ok(size) = DwmQueryThumbnailSourceSize(shown.id) else { return };
        let r = fitted((size.cx, size.cy), shown.rect);
        let properties = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: r.x,
                top: r.y,
                right: r.x + r.width,
                bottom: r.y + r.height,
            },
            opacity: opacity.min(255) as u8,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = DwmUpdateThumbnailProperties(shown.id, &properties);
    }
}

/// The largest place with the window's own shape, in the middle of `room`.
/// A small window doesn't get blown up.
fn fitted((width, height): (i32, i32), room: PixelRect) -> PixelRect {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (room.width as f32 / width).min(room.height as f32 / height).min(1.0);
    let (w, h) = ((width * scale) as i32, (height * scale) as i32);
    PixelRect {
        x: room.x + (room.width - w) / 2,
        y: room.y + (room.height - h) / 2,
        width: w,
        height: h,
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_TIMER {
        // SAFETY: passes on exactly what Windows gave us.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    SHOWN.with_borrow_mut(|shown| {
        let done = DELAY_MS + FADE_MS;
        for one in shown.iter_mut().filter(|s| s.age < done) {
            one.age += STEP_MS;
            place(one);
        }
        if shown.iter().all(|s| s.age >= done) {
            // SAFETY: the timer belongs to this window.
            let _ = unsafe { KillTimer(Some(window), TIMER) };
        }
    });
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape() {
        let room = PixelRect { x: 10, y: 20, width: 200, height: 100 };
        let wide = fitted((2000, 500), room);
        assert_eq!(wide, PixelRect { x: 10, y: 45, width: 200, height: 50 });
        let tall = fitted((500, 1000), room);
        assert_eq!(tall, PixelRect { x: 85, y: 20, width: 50, height: 100 });
        assert_eq!(fitted((50, 50), room), PixelRect { x: 85, y: 45, width: 50, height: 50 });
        assert_eq!(fitted((0, 0), room).width, 1);
    }
}
