//! Reserves room for the bar and for the strip at the top, so that maximized
//! windows don't cover them.
//!
//! Windows calls this an "app bar". The calls go to Explorer and wait for its
//! answer, so they have a thread and hidden windows of their own.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use bar_core::layout::PixelRect;
use bar_core::state::Event;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABN_POSCHANGED, APPBARDATA,
    SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, WM_APP,
};

use crate::window::{Notifier, hidden};
use crate::{Result, log};

/// Explorer tells an app bar about changes with this message.
const WM_APPBAR: u32 = WM_APP + 1;
/// Something is waiting in the channel.
const WM_WAKE: u32 = WM_APP + 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wish {
    pub monitor: PixelRect,
    pub side: Side,
    /// In pixels.
    pub height: i32,
}
type Strips = Arc<Mutex<Vec<(Wish, PixelRect)>>>;

/// Gives everything back when it is dropped. Explorer also does that itself
/// when the process ends.
pub struct Reservation {
    wishes: Option<Sender<Vec<Wish>>>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    strips: Strips,
}

impl Reservation {
    /// `Event::DisplayChanged` says that there is something new in `strip_on`.
    pub fn start(notifier: Notifier) -> Result<Self> {
        let (wishes, incoming) = channel();
        let (ready, started) = channel();
        let strips = Strips::default();
        let shared = strips.clone();
        let thread = thread::spawn(move || {
            // SAFETY: takes no arguments.
            let _ = ready.send(unsafe { GetCurrentThreadId() });
            run(incoming, shared, notifier);
        });
        let thread_id = started.recv().map_err(|_| "the thread for reserved space ended")?;
        Ok(Self { wishes: Some(wishes), thread_id, thread: Some(thread), strips })
    }

    pub fn wish(&self, wishes: Vec<Wish>) {
        if let Some(sender) = &self.wishes {
            let _ = sender.send(wishes);
            self.wake();
        }
    }

    /// What Explorer agreed to on this monitor.
    pub fn strip_on(&self, monitor: PixelRect, side: Side) -> Option<PixelRect> {
        let strips = self.strips.lock().unwrap_or_else(PoisonError::into_inner);
        let mut found = strips.iter().filter(|(w, _)| (w.monitor, w.side) == (monitor, side));
        found.next().map(|(_, strip)| *strip)
    }

    fn wake(&self) {
        // SAFETY: only sends a message without data. If the thread is gone, the
        // call fails and nothing happens.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.wishes = None;
        self.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Strip {
    window: HWND,
    wish: Wish,
}

thread_local! {
    /// Explorer moved something, so the places have to be asked for again.
    static MOVED: RefCell<bool> = const { RefCell::new(false) };
}

fn run(incoming: Receiver<Vec<Wish>>, shared: Strips, notifier: Notifier) {
    let mut strips: Vec<Strip> = Vec::new();
    let mut message = MSG::default();
    loop {
        let mut changed = MOVED.take();
        loop {
            match incoming.try_recv() {
                Ok(wishes) => {
                    if strips.iter().map(|s| s.wish).ne(wishes.iter().copied()) {
                        strips.drain(..).for_each(remove);
                        strips = wishes.into_iter().filter_map(add).collect();
                        changed = true;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    strips.drain(..).for_each(remove);
                    return;
                }
            }
        }
        if changed {
            let new: Vec<_> = strips.iter().map(|s| (s.wish, claim(s))).collect();
            let mut old = shared.lock().unwrap_or_else(PoisonError::into_inner);
            if *old != new {
                log::write(&format!("reserved: {new:?}"));
                *old = new;
                drop(old);
                notifier.send(Event::DisplayChanged);
            }
        }
        // SAFETY: `message` is valid for writing. Our own message has no window
        // and only ends the wait.
        unsafe {
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                return;
            }
            DispatchMessageW(&message);
        }
    }
}

fn data(window: HWND, side: Side) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        uCallbackMessage: WM_APPBAR,
        uEdge: match side {
            Side::Top => ABE_TOP,
            Side::Bottom => ABE_BOTTOM,
        },
        ..Default::default()
    }
}

fn add(wish: Wish) -> Option<Strip> {
    let window = hidden("Strip", Some(procedure)).map_err(|why| log::write(&why)).ok()?;
    // SAFETY: the structure has its size filled in, and the window is ours.
    if unsafe { SHAppBarMessage(ABM_NEW, &mut data(window, wish.side)) } == 0 {
        log::write("Explorer reserves no space for the bar");
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(window) };
        return None;
    }
    Some(Strip { window, wish })
}

/// Asks where the strip may be, then takes that place.
fn claim(strip: &Strip) -> PixelRect {
    let Wish { monitor, side, height } = strip.wish;
    let (left, right) = (monitor.x, monitor.x + monitor.width);
    let (top, bottom) = match side {
        Side::Top => (monitor.y, monitor.y + height),
        Side::Bottom => (monitor.y + monitor.height - height, monitor.y + monitor.height),
    };
    let mut data = data(strip.window, side);
    data.rc = RECT { left, top, right, bottom };
    // SAFETY: the structure has its size filled in, and the window is registered.
    unsafe {
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        // Explorer only moves the outer edge, past another bar.
        match side {
            Side::Top => data.rc.bottom = data.rc.top + height,
            Side::Bottom => data.rc.top = data.rc.bottom - height,
        }
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
    PixelRect {
        x: data.rc.left,
        y: data.rc.top,
        width: data.rc.right - data.rc.left,
        height: data.rc.bottom - data.rc.top,
    }
}

fn remove(strip: Strip) {
    // SAFETY: the window is registered and belongs to this thread.
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut data(strip.window, strip.wish.side));
        let _ = DestroyWindow(strip.window);
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_APPBAR {
        if wparam.0 as u32 == ABN_POSCHANGED {
            MOVED.set(true);
        }
        return LRESULT(0);
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
