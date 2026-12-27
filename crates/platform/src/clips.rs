//! Tells the app about every text that is copied, while the history is on.
//!
//! Reading the clipboard can wait for the program that owns the text, so this
//! has a thread and a hidden window of its own.

use std::cell::Cell;
use std::sync::mpsc::channel;
use std::thread;

use bar_core::state::Event;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, IsClipboardFormatAvailable, RegisterClipboardFormatW,
    RemoveClipboardFormatListener,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW,
    WM_CLIPBOARDUPDATE, WM_QUIT,
};
use windows::core::{PCWSTR, w};

use crate::clipboard::Clipboard;
use crate::window::{Notifier, hidden};
use crate::{Result, log};

thread_local! {
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// Listens as long as this value exists.
pub struct Listener {
    thread: u32,
}

impl Listener {
    pub fn start(notifier: Notifier) -> Result<Self> {
        let (ready, answer) = channel();
        thread::spawn(move || {
            let window = match open() {
                Ok(window) => window,
                Err(why) => {
                    let _ = ready.send(Err(why));
                    return;
                }
            };
            // SAFETY: only asks for a number.
            let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
            run(window, &notifier);
        });
        let thread = answer.recv().map_err(|_| "the clipboard thread ended")??;
        Ok(Self { thread })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Nobody waits for the thread: another program may hold it up.
        // SAFETY: plain numbers. If the thread is gone, nothing happens.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn open() -> Result<HWND> {
    let window = hidden("Clips", Some(procedure))?;
    // SAFETY: the window belongs to this thread.
    match unsafe { AddClipboardFormatListener(window) } {
        Ok(()) => Ok(window),
        Err(e) => {
            close(window);
            Err(format!("listening to the clipboard: {e}"))
        }
    }
}

fn close(window: HWND) {
    // SAFETY: the window belongs to this thread.
    let _ = unsafe { DestroyWindow(window) };
}

fn run(window: HWND, notifier: &Notifier) {
    let private = Private::known();
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing, and the window is this thread's.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
            if CHANGED.take()
                && let Some(text) = copied(window, &private)
            {
                notifier.send(Event::Clip(text));
            }
        }
        let _ = RemoveClipboardFormatListener(window);
    }
    close(window);
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_CLIPBOARDUPDATE {
        CHANGED.set(true);
        return LRESULT(0);
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The marks that password managers put next to a secret. The first two are
/// Microsoft's, the third is older and still in use.
struct Private {
    exclude: u32,
    may_keep: u32,
    ignore: u32,
}

impl Private {
    fn known() -> Self {
        // SAFETY: the names are constants. Windows gives every program the same
        // number for the same name.
        let number = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        Self {
            exclude: number(w!("ExcludeClipboardContentFromMonitorProcessing")),
            may_keep: number(w!("CanIncludeInClipboardHistory")),
            ignore: number(w!("Clipboard Viewer Ignore")),
        }
    }

    fn marks(&self, clipboard: &Clipboard) -> bool {
        // SAFETY: only asks whether there is something with this number.
        let has = |format| unsafe { IsClipboardFormatAvailable(format) }.is_ok();
        if has(self.exclude) || has(self.ignore) {
            return true;
        }
        // Only a readable "yes" counts, if the mark is there at all.
        has(self.may_keep)
            && clipboard
                .read(self.may_keep, 64)
                .and_then(|bytes| Some(u32::from_ne_bytes(*bytes.first_chunk()?)))
                .is_none_or(|allowed| allowed == 0)
    }
}

fn copied(window: HWND, private: &Private) -> Option<String> {
    let clipboard = Clipboard::open(Some(window)).map_err(|why| log::write(&why)).ok()?;
    if private.marks(&clipboard) { None } else { clipboard.text() }
}
