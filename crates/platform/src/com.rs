//! COM has to be started on every thread that uses it.

use std::marker::PhantomData;

use windows::Win32::System::Com::{
    COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx,
    CoUninitialize,
};

use crate::Result;

/// COM runs on this thread while this value exists. Shell functions expect the
/// single-threaded kind, which `start` gives.
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn start() -> Result<Self> {
        Self::with(COINIT_APARTMENTTHREADED)
    }

    /// For threads that wait for sound and media. Events reach them without a
    /// message loop.
    pub fn start_free() -> Result<Self> {
        Self::with(COINIT_MULTITHREADED)
    }

    fn with(kind: COINIT) -> Result<Self> {
        // SAFETY: matched by CoUninitialize in `drop`, on the same thread,
        // because the marker keeps this type from being sent to another one.
        unsafe { CoInitializeEx(None, kind | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map(|()| Self(PhantomData))
            .map_err(|e| format!("starting COM: {e}"))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: matches the start on this thread. The owner drops its COM
        // objects first.
        unsafe { CoUninitialize() };
    }
}
