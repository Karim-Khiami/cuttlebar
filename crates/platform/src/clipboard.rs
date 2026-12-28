//! Reading and writing text on the clipboard.

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

use crate::{HWND, Result, wide};

/// Open while this value exists. Only one program at a time can have it.
pub(crate) struct Clipboard(());

impl Clipboard {
    pub(crate) fn open(owner: Option<HWND>) -> Result<Self> {
        let mut last = String::new();
        // Another program may have it open for a moment.
        for _ in 0..8 {
            // SAFETY: the owner is a window of this thread, or nobody.
            match unsafe { OpenClipboard(owner) } {
                Ok(()) => return Ok(Self(())),
                Err(e) => last = e.to_string(),
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(format!("another program keeps the clipboard: {last}"))
    }

    /// The bytes of one format.
    pub(crate) fn read(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open. The memory belongs to it and is only
        // read while it is locked, and only as far as it goes.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let size = GlobalSize(memory);
            let bytes = (size <= most).then(|| std::slice::from_raw_parts(start, size).to_vec());
            let _ = GlobalUnlock(memory);
            bytes
        }
    }

    pub(crate) fn text(&self) -> Option<String> {
        const MOST: usize = 4_000_000;
        let bytes = self.read(u32::from(CF_UNICODETEXT.0), MOST)?;
        let units: Vec<u16> =
            bytes.as_chunks().0.iter().map(|pair| u16::from_ne_bytes(*pair)).collect();
        let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        Some(String::from_utf16_lossy(&units[..end]))
    }

    pub(crate) fn empty(&self) -> Result<()> {
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }.map_err(|e| format!("emptying the clipboard: {e}"))
    }

    /// Call `empty` first.
    pub(crate) fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the memory is as large as what is copied into it. After
        // SetClipboardData it belongs to the clipboard.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return Err("no memory for the clipboard".into());
            }
            start.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(format, Some(HANDLE(memory.0))).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this value has it open.
        let _ = unsafe { CloseClipboard() };
    }
}

pub(crate) fn text() -> Option<String> {
    Clipboard::open(None).ok()?.text()
}

pub(crate) fn bytes_of(text: &str) -> Vec<u8> {
    wide(text).into_iter().flat_map(u16::to_ne_bytes).collect()
}

/// `owner` is a window of the calling thread.
pub(crate) fn put_text(owner: HWND, text: &str) -> Result<()> {
    let clipboard = Clipboard::open(Some(owner))?;
    clipboard.empty()?;
    clipboard.write(u32::from(CF_UNICODETEXT.0), &bytes_of(text))
}
