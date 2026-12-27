//! Shortcuts, and the folders where Windows looks for them.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_UserProgramFiles, IShellLinkW, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, Interface, PCWSTR};

use crate::{Result, wide};

/// The real desktop folder, also when OneDrive has moved it.
pub fn desktop() -> Result<PathBuf> {
    folder(&FOLDERID_Desktop)
}

/// The user's own part of the Start menu.
pub fn start_menu() -> Result<PathBuf> {
    folder(&FOLDERID_Programs)
}

/// Where programs go that are only for this user.
pub fn programs() -> Result<PathBuf> {
    folder(&FOLDERID_UserProgramFiles)
}

fn folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: Windows returns text that ends with a zero and that we must free.
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)
            .map_err(|e| format!("finding a folder of the user: {e}"))?;
        let path = text.to_string();
        CoTaskMemFree(Some(text.0 as *const _));
        path.map(PathBuf::from).map_err(|e| format!("reading a folder's path: {e}"))
    }
}

pub fn create(file: &Path, program: &Path, args: &str, description: &str) -> Result<()> {
    // COM is set up per thread. A short-lived thread keeps that away from the
    // caller, whatever the caller has set up for itself.
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                // SAFETY: matched by CoUninitialize below on the same thread.
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                    .ok()
                    .map_err(|e| format!("starting COM: {e}"))?;
                let result = save(file, program, args, description);
                // SAFETY: `save` has released all COM objects of this thread.
                unsafe { CoUninitialize() };
                result
            })
            .join()
            .map_err(|_| String::from("the shortcut thread died"))?
    })
}

fn save(file: &Path, program: &Path, args: &str, description: &str) -> Result<()> {
    let text = |p: &Path| p.to_str().map(wide).ok_or("the path is not valid text");
    let (file_w, program_w) = (text(file)?, text(program)?);
    let folder_w = text(program.parent().unwrap_or(Path::new(".")))?;
    let (args_w, description_w) = (wide(args), wide(description));
    let write = || -> windows::core::Result<()> {
        // SAFETY: COM is running on this thread, and all strings end with a
        // zero and live until the end of the function.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(PCWSTR(program_w.as_ptr()))?;
            link.SetArguments(PCWSTR(args_w.as_ptr()))?;
            link.SetWorkingDirectory(PCWSTR(folder_w.as_ptr()))?;
            link.SetDescription(PCWSTR(description_w.as_ptr()))?;
            link.cast::<IPersistFile>()?.Save(PCWSTR(file_w.as_ptr()), true)
        }
    };
    write().map_err(|e| format!("saving {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_a_shortcut_file() {
        let file = std::env::temp_dir().join(format!("bar-shortcut-{}.lnk", std::process::id()));
        create(&file, Path::new(r"C:\Windows\notepad.exe"), "--undo", "test").unwrap();
        let bytes = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(bytes[..4], [0x4C, 0, 0, 0], "the first bytes of every shortcut file");
    }
}
