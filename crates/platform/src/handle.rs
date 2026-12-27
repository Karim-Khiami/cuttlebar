use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::WaitForSingleObject;

/// A kernel handle that closes itself.
#[derive(Debug)]
pub struct Handle(HANDLE);

// SAFETY: a kernel handle is a number that is valid in the whole process, and
// Windows allows any thread to use or close it.
unsafe impl Send for Handle {}
// SAFETY: waiting on or setting a kernel object from several threads is allowed.
unsafe impl Sync for Handle {}

impl Handle {
    /// Takes over a handle that nobody else will close.
    pub(crate) fn new(raw: HANDLE) -> Self {
        Self(raw)
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }

    /// `true` when the object is signaled within the time.
    pub fn wait(&self, milliseconds: u32) -> bool {
        // SAFETY: the handle is open for as long as `self` exists.
        unsafe { WaitForSingleObject(self.0, milliseconds) == WAIT_OBJECT_0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `self` owns the handle, so this is the only close.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
