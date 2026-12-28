//! Everything that talks to Windows. This crate draws nothing.

pub mod appbar;
pub mod audio;
pub mod autostart;
pub mod awake;
mod background;
mod brightness;
mod clipboard;
pub mod clips;
pub mod com;
pub mod console;
pub mod crash;
pub mod desk;
pub mod drop;
pub mod files;
pub mod find;
pub mod hook;
pub mod hotkey;
pub mod icons;
pub mod keys;
mod load;
mod loan;
pub mod log;
pub mod look;
pub mod media;
pub mod monitor;
pub mod net;
mod notices;
pub mod open_windows;
pub mod overlay;
pub mod picture;
pub mod pins;
pub mod previews;
pub mod process;
mod radios;
pub mod registry;
pub mod session;
pub mod shortcut;
pub mod signed;
pub mod sync;
pub mod system;
pub mod taskbar;
mod weather;
mod wifi;
pub mod window;
pub mod work;
mod zones;

mod handle;

pub use handle::Handle;
pub use windows::Win32::Foundation::HWND;

/// Errors become text early: they are only ever logged or shown.
pub type Result<T> = std::result::Result<T, String>;

/// UTF-16 with a zero at the end, for Windows calls that take a string pointer.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
