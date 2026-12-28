//! The two windows on each monitor. Both cover it completely.
//!
//! The glass window shows everything and lets every click through. The input
//! window shows nothing, and its region is cut to the islands. So islands can
//! move and grow without moving a window, and a click beside them reaches the
//! app below.

use std::cell::Cell;

use bar_core::layout::{PixelRect, to_dip};
use bar_core::state::{Event, MouseButton};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, ScreenToClient, SetWindowRgn,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_ARROW, IDC_IBEAM, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, SW_HIDE, SW_SHOWNA,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetCursor, SetLayeredWindowAttributes, SetPropW,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WHEEL_DELTA, WINDOW_EX_STYLE, WM_CAPTURECHANGED,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WNDPROC,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::window::{class, push};
use crate::{Result, drop, log};

/// `WM_MOUSELEAVE` lives with the controls in the headers.
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

thread_local! {
    /// Windows tells us once that the pointer left, if we asked for it.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    /// The pointer is over text that can be edited.
    static BEAM: Cell<bool> = const { Cell::new(false) };
    /// The input windows of this thread.
    static OURS: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn is_ours(window: HWND) -> bool {
    OURS.with_borrow(|ours| ours.contains(&(window.0 as isize)))
}

/// Over text, the pointer is a thin line, as everywhere in Windows.
pub fn beam(on: bool) {
    BEAM.set(on);
    // SAFETY: loads a picture that belongs to Windows. Until the pointer moves
    // the next time, nobody asks for its shape, so it changes here.
    unsafe {
        if let Ok(shape) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
            SetCursor(Some(shape));
        }
    }
}

pub struct Overlay {
    glass: HWND,
    input: HWND,
    shown: bool,
    region: Vec<PixelRect>,
}

impl Overlay {
    /// Hidden windows over a monitor. `number` comes back in every pointer event.
    pub fn create(number: usize, monitor: PixelRect, dpi: u32) -> Result<Self> {
        let glass = glass("Glass", true, monitor)?;
        let style = WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
        let input = window("Input", style, monitor, Some(procedure));
        let input = input.inspect_err(|_| {
            // SAFETY: the window was just created on this thread.
            let _ = unsafe { DestroyWindow(glass) };
        })?;
        // SAFETY: the window belongs to this thread. The number fits next to the
        // scaling in 64 bits.
        unsafe { SetWindowLongPtrW(input, GWLP_USERDATA, (number as isize) << 32 | dpi as isize) };
        OURS.with_borrow_mut(|ours| ours.push(input.0 as isize));
        drop::listen(input);
        let mut overlay = Self { glass, input, shown: false, region: vec![PixelRect::default()] };
        overlay.set_input(&[]);
        Ok(overlay)
    }

    /// The window to draw into.
    pub fn glass(&self) -> HWND {
        self.glass
    }

    pub fn show(&mut self, on: bool) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        if !on {
            INSIDE.set(false);
        }
        let how = if on { SW_SHOWNA } else { SW_HIDE };
        for window in [self.glass, self.input] {
            // SAFETY: the windows belong to this thread.
            unsafe {
                let _ = ShowWindow(window, how);
                if on {
                    // Another window on top may have come up meanwhile.
                    let keep = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                    let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, keep);
                }
            }
        }
    }

    /// Only these parts take clicks. Pixels from the monitor's corner.
    pub fn set_input(&mut self, parts: &[PixelRect]) {
        if self.region == parts {
            return;
        }
        self.region = parts.to_vec();
        // SAFETY: the regions are ours until SetWindowRgn takes over the first
        // one. The others are deleted right after they were added.
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for r in parts {
                let part = CreateRectRgn(r.x, r.y, r.x + r.width, r.y + r.height);
                CombineRgn(Some(all), Some(all), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            if SetWindowRgn(self.input, Some(all), false) == 0 {
                let _ = DeleteObject(all.into());
            }
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        OURS.with_borrow_mut(|ours| ours.retain(|w| *w != self.input.0 as isize));
        INSIDE.set(false);
        drop::stop(self.input);
        for window in [self.input, self.glass] {
            // SAFETY: the windows belong to this thread.
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// A window that shows glass and lets every click through.
pub(crate) fn glass(kind: &str, topmost: bool, place: PixelRect) -> Result<HWND> {
    let above = if topmost { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
    let style = above | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
    let window = window(kind, style, place, Some(procedure))?;
    let on = BOOL(1);
    // SAFETY: the window belongs to this thread. `on` has the size that is
    // passed along.
    unsafe {
        if let Err(e) = DwmSetWindowAttribute(
            window,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const on).cast(),
            size_of::<BOOL>() as u32,
        ) {
            log::write(&format!("no blur behind the glass: {e}"));
        }
        if let Err(e) = SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) {
            let _ = DestroyWindow(window);
            return Err(format!("click-through: {e}"));
        }
    }
    Ok(window)
}

pub(crate) fn window(
    kind: &str,
    extra: WINDOW_EX_STYLE,
    place: PixelRect,
    procedure: WNDPROC,
) -> Result<HWND> {
    let name = class(kind, procedure)?;
    // SAFETY: the class exists and the name lives through the call. The
    // property's name is a constant, and its value is only a number.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | extra,
            PCWSTR(name.as_ptr()),
            PCWSTR(name.as_ptr()),
            WS_POPUP,
            place.x,
            place.y,
            place.width,
            place.height,
            None,
            None,
            None,
            None,
        )
        .map_err(|e| format!("window {kind}: {e}"))?;
        // Documented for windows that cover a monitor without being a
        // full-screen app. Without it, Windows would treat the bar like a game.
        let _ =
            SetPropW(window, w!("NonRudeHWND"), Some(HANDLE(std::ptr::without_provenance_mut(1))));
        Ok(window)
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use MouseButton::{Left, Middle, Right};
    match message {
        WM_MOUSEMOVE => {
            tell_when_it_leaves(window);
            let (screen, x, y) = place(window, lparam);
            push(Event::Moved { screen, x, y });
        }
        WM_MOUSELEAVE => {
            INSIDE.set(false);
            // With a button down, the pointer may go anywhere and is still ours.
            // `tell_when_it_leaves` asks again when that is over.
            // SAFETY: only reads which of this thread's windows has the mouse.
            if unsafe { GetCapture() } != window {
                push(Event::Gone);
            }
        }
        WM_LBUTTONDOWN => press(window, lparam, Left),
        WM_MBUTTONDOWN => press(window, lparam, Middle),
        WM_RBUTTONDOWN => press(window, lparam, Right),
        WM_LBUTTONUP => release(window, lparam, Left),
        WM_MBUTTONUP => release(window, lparam, Middle),
        WM_RBUTTONUP => release(window, lparam, Right),
        // The parameter is the window that has the mouse now.
        WM_CAPTURECHANGED if lparam.0 != window.0 as isize => {
            push(Event::MouseTaken);
            tell_when_it_leaves(window);
        }
        WM_MOUSEWHEEL => {
            // Unlike the others, this message has the place on the desktop.
            let (x, y) = (lparam.0 as i16, (lparam.0 >> 16) as i16);
            let mut place = POINT { x: x.into(), y: y.into() };
            // SAFETY: the window belongs to this thread, and `place` is ours.
            let _ = unsafe { ScreenToClient(window, &mut place) };
            let (screen, x, y) = dips(window, place);
            let turns = f32::from((wparam.0 >> 16) as i16) / WHEEL_DELTA as f32;
            push(Event::Wheel { screen, x, y, turns });
        }
        WM_SETCURSOR if BEAM.get() => {
            beam(true);
            return LRESULT(1);
        }
        // The focus stays where it is.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => push(Event::DisplayChanged),
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn press(window: HWND, lparam: LPARAM, button: MouseButton) {
    // SAFETY: the window belongs to this thread. While the button is down, we
    // also hear about the pointer outside the islands.
    unsafe { SetCapture(window) };
    let (screen, x, y) = place(window, lparam);
    push(Event::Pressed { screen, x, y, button });
}

fn release(window: HWND, lparam: LPARAM, button: MouseButton) {
    let (screen, x, y) = place(window, lparam);
    // First, because `ReleaseCapture` tells this window about it.
    push(Event::Released { screen, x, y, button });
    // SAFETY: gives up what `press` took.
    let _ = unsafe { ReleaseCapture() };
    // It may have been let go outside, and nothing else would say so.
    tell_when_it_leaves(window);
}

/// If the pointer is somewhere else already, Windows says so right away.
fn tell_when_it_leaves(window: HWND) {
    if INSIDE.replace(true) {
        return;
    }
    let mut leave = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        ..Default::default()
    };
    // SAFETY: the structure has its size filled in.
    let _ = unsafe { TrackMouseEvent(&mut leave) };
}

/// The monitor's number and the place in dips.
fn place(window: HWND, lparam: LPARAM) -> (usize, f32, f32) {
    // The low half is x and the high half is y, both with a sign.
    let half = |bits: isize| i32::from((bits & 0xFFFF) as i16);
    dips(window, POINT { x: half(lparam.0), y: half(lparam.0 >> 16) })
}

/// The monitor's number, and a place in the window in dips.
pub(crate) fn dips(window: HWND, place: POINT) -> (usize, f32, f32) {
    let (screen, dpi) = number(window);
    (screen, to_dip(place.x, dpi), to_dip(place.y, dpi))
}

/// The monitor's number and scaling.
fn number(window: HWND) -> (usize, u32) {
    // SAFETY: the window belongs to this thread. `create` stored the number.
    let data = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) };
    ((data >> 32) as usize, ((data & 0xFFFF_FFFF) as u32).max(1))
}
