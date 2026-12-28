//! The guard's emergency key, and a wait that also notices it.

use windows::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    WM_HOTKEY,
};

use crate::{Handle, Result};

const ID: i32 = 1;

/// Ctrl+Alt+Shift+U. Works without a window and without a keyboard hook, even
/// while the main process hangs. Belongs to the thread that created it.
pub struct UndoKey(());

impl UndoKey {
    pub fn register() -> Result<Self> {
        let modifiers: HOT_KEY_MODIFIERS = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
        // SAFETY: plain numbers. Without a window the message goes to this thread.
        unsafe { RegisterHotKey(None, ID, modifiers, u32::from(b'U')) }
            .map(|()| Self(()))
            .map_err(|e| format!("registering Ctrl+Alt+Shift+U: {e}"))
    }
}

impl Drop for UndoKey {
    fn drop(&mut self) {
        // SAFETY: the key was registered on this thread under this number.
        let _ = unsafe { UnregisterHotKey(None, ID) };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// The object at this position is signaled.
    Object(usize),
    UndoKey,
    Timeout,
}

/// Sleeps until an object is signaled, the undo key is pressed or the time is over.
pub fn wait(objects: &[&Handle], milliseconds: u32) -> Result<Wake> {
    let raw: Vec<_> = objects.iter().map(|h| h.raw()).collect();
    loop {
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writing and only belongs to this thread.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_HOTKEY {
                return Ok(Wake::UndoKey);
            }
        }
        // SAFETY: the borrowed handles stay open during the wait.
        let result = unsafe {
            MsgWaitForMultipleObjectsEx(Some(&raw), milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if result == WAIT_TIMEOUT {
            return Ok(Wake::Timeout);
        }
        if result == WAIT_FAILED {
            return Err(format!("waiting: {}", windows::core::Error::from_thread()));
        }
        let index = (result.0 - WAIT_OBJECT_0.0) as usize;
        if index < raw.len() {
            return Ok(Wake::Object(index));
        }
        // Otherwise a message arrived. The loop looks at it.
    }
}
