//! The app's name, and every other name that is built from it.

use std::sync::OnceLock;

/// The one place to rename the app, together with the next line and `[[bin]]` in
/// `crates/shell/Cargo.toml`.
pub const APP_NAME: &str = "Cuttlebar";
/// The installed program. The file that was downloaded may have another name.
pub const PROGRAM: &str = "cuttlebar.exe";
/// The name up to version 0.5.0. It is only used to take over from such a copy.
pub const FORMER_NAME: &str = "Tidebar";

static COPY: OnceLock<String> = OnceLock::new();

/// A copy with a data folder of its own also gets names of its own. Otherwise a
/// test copy and the user's real bar would find each other's windows, and one
/// `--quit` would close both. Call this once, before any name is used.
pub fn separate(data_folder: &str) {
    let _ = COPY.set(copy_id(data_folder));
}

/// Eight digits that only depend on the folder (FNV-1a). `tools/common.py` works
/// them out the same way.
fn copy_id(folder: &str) -> String {
    let folder = folder.to_lowercase();
    let mix = |sum: u32, byte: u8| (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    format!("{:08x}", folder.bytes().fold(0x811C_9DC5, mix))
}

fn name_in(app: &str, purpose: &str) -> String {
    match COPY.get() {
        Some(id) => format!("{app}.{id}.{purpose}"),
        None => format!("{app}.{purpose}"),
    }
}

/// Name of a mutex or event that all processes of this copy share. `app` is
/// `APP_NAME`, or the former name to find an older version.
pub fn object_name(app: &str, purpose: &str) -> String {
    format!("Local\\{}", name_in(app, purpose))
}

/// The same for all copies in this login session, whatever their data folder is.
pub fn common_name(app: &str, purpose: &str) -> String {
    format!("Local\\{app}.{purpose}")
}

/// Window class name for one kind of window.
pub fn window_class(kind: &str) -> String {
    name_in(APP_NAME, kind)
}

/// Held by the main process for as long as it lives.
pub const MUTEX_MAIN: &str = "Main";
/// Held by the one copy that has hidden the taskbar. There is never a second.
pub const MUTEX_FULL: &str = "Full";
/// Set by `--quit`.
pub const EVENT_QUIT: &str = "Quit";
/// Set by the guard once it is watching.
pub const EVENT_GUARD_READY: &str = "GuardReady";
/// Set by the main process once its bar is on screen.
pub const EVENT_UP: &str = "Up";
/// Set when the user clicks "Keep".
pub const EVENT_KEEP: &str = "Keep";
/// One of these two is set as soon as the first full-screen game has started.
/// The guard then gives its key back to Windows, or takes it again.
pub const EVENT_GAME_ON: &str = "GameOn";
pub const EVENT_GAME_OFF: &str = "GameOff";
/// Set when the user wants the other shell back.
pub const EVENT_UNDO: &str = "Undo";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_always_gives_the_same_name() {
        // The value for "a" is the one that the authors of the hash publish.
        assert_eq!(copy_id("a"), "e40c292c");
        assert_eq!(copy_id(r"C:\Some\Folder"), copy_id(r"c:\some\folder"));
        assert_ne!(copy_id(r"C:\one"), copy_id(r"C:\two"));
    }
}
