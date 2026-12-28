//! Named objects that let separate copies of the app talk to each other.

use bar_core::app::{APP_NAME, MUTEX_FULL, MUTEX_MAIN, common_name, object_name};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError, WIN32_ERROR};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, OpenMutexW, ResetEvent,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows::core::PCWSTR;

use crate::{Handle, Result, wide};

/// Held by the main process. Windows releases it when the process ends, for any reason.
pub struct SingleInstance(#[expect(dead_code, reason = "only kept open")] Handle);

impl SingleInstance {
    /// `None` when another copy is running.
    pub fn acquire() -> Result<Option<Self>> {
        Self::named(&object_name(APP_NAME, MUTEX_MAIN))
    }

    /// For the copy that hides the taskbar, whatever its data folder is.
    pub fn acquire_taskbar() -> Result<Option<Self>> {
        Self::named(&common_name(APP_NAME, MUTEX_FULL))
    }

    fn named(name: &str) -> Result<Option<Self>> {
        let name = wide(name);
        // SAFETY: `name` ends with a zero and lives through the call. The error is
        // cleared first, because success leaves an old value in place.
        let (mutex, error) = unsafe {
            SetLastError(WIN32_ERROR(0));
            let mutex = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
            (mutex, GetLastError())
        };
        let handle = Handle::new(mutex.map_err(|e| format!("creating the mutex: {e}"))?);
        Ok((error != ERROR_ALREADY_EXISTS).then_some(Self(handle)))
    }

    /// Is a main process alive right now?
    pub fn exists() -> bool {
        Self::exists_as(APP_NAME)
    }

    /// The same for a version with another name.
    pub fn exists_as(app: &str) -> bool {
        Self::is_held(&object_name(app, MUTEX_MAIN))
    }

    /// Has a version with this name hidden the taskbar?
    pub fn has_taskbar(app: &str) -> bool {
        Self::is_held(&common_name(app, MUTEX_FULL))
    }

    fn is_held(name: &str) -> bool {
        let name = wide(name);
        // SAFETY: `name` ends with a zero and lives through the call.
        let opened =
            unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())) };
        opened.map(Handle::new).is_ok()
    }
}

/// An event that stays set until the last handle to it is closed.
pub struct NamedEvent(Handle);

impl NamedEvent {
    /// Opens the event, or creates it unset.
    pub fn create(purpose: &str) -> Result<Self> {
        Self::create_as(APP_NAME, purpose)
    }

    /// The same for a version with another name.
    pub fn create_as(app: &str, purpose: &str) -> Result<Self> {
        let name = wide(&object_name(app, purpose));
        // SAFETY: `name` ends with a zero and lives through the call.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) };
        event.map(|e| Self(Handle::new(e))).map_err(|e| format!("creating event {purpose}: {e}"))
    }

    /// Sets the event if some process is listening for it.
    pub fn signal_existing(purpose: &str) -> bool {
        Self::signal_existing_as(APP_NAME, purpose)
    }

    pub fn signal_existing_as(app: &str, purpose: &str) -> bool {
        let name = wide(&object_name(app, purpose));
        // SAFETY: `name` ends with a zero and lives through the call.
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) };
        event.is_ok_and(|e| Self(Handle::new(e)).set().is_ok())
    }

    pub fn set(&self) -> Result<()> {
        // SAFETY: the handle is open and was opened with the right to modify.
        unsafe { SetEvent(self.0.raw()) }.map_err(|e| format!("setting an event: {e}"))
    }

    pub fn reset(&self) -> Result<()> {
        // SAFETY: as in `set`.
        unsafe { ResetEvent(self.0.raw()) }.map_err(|e| format!("resetting an event: {e}"))
    }

    pub fn wait(&self, milliseconds: u32) -> bool {
        self.0.wait(milliseconds)
    }

    pub fn handle(&self) -> &Handle {
        &self.0
    }
}
