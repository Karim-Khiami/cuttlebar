//! Small files that must survive a crash or a power cut.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::PCWSTR;

use crate::{Result, wide};

/// Writes a file so that after a crash there is either the old or the new
/// content, never half of it. Returns once the data is on the disk.
pub fn write_safely(path: &Path, text: &str) -> Result<()> {
    let fail = |step: &str, e: &dyn std::fmt::Display| format!("{step} {}: {e}", path.display());
    let folder = path.parent().ok_or("the file has no folder")?;
    fs::create_dir_all(folder).map_err(|e| fail("creating the folder of", &e))?;

    let temporary = path.with_extension("new");
    let mut file = File::create(&temporary).map_err(|e| fail("creating", &e))?;
    file.write_all(text.as_bytes()).map_err(|e| fail("writing", &e))?;
    file.sync_all().map_err(|e| fail("flushing", &e))?;
    drop(file);

    let from = wide(temporary.to_str().ok_or("the path is not valid text")?);
    let to = wide(path.to_str().ok_or("the path is not valid text")?);
    // SAFETY: both strings end with a zero and live through the call.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| fail("replacing", &e))
}

/// Puts a finished file in the place of another one. Windows holds a program for
/// a moment after its end, and so does a virus scanner that looks at it. So this
/// tries again for a while.
pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(10);
    let start = Instant::now();
    loop {
        match fs::rename(new, old) {
            Err(e) if is_held(&e) && start.elapsed() < PATIENCE => {
                thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

fn is_held(error: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = ERROR_SHARING_VIOLATION.0 as i32;
    error.kind() == ErrorKind::PermissionDenied || error.raw_os_error() == Some(SHARING_VIOLATION)
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    #[test]
    fn waits_for_a_file_that_somebody_still_holds() {
        let folder = std::env::temp_dir().join(format!("bar-held-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (old, new) = (folder.join("old.exe"), folder.join("new.exe"));
        fs::write(&old, "old").unwrap();
        fs::write(&new, "new").unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
        assert!(is_held(&fs::rename(&new, &old).unwrap_err()));
        let holder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        replace(&new, &old).unwrap();
        holder.join().unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), "new");
        assert!(!new.exists());
        // Something else is an error at once.
        let start = Instant::now();
        assert!(replace(&new, &old).is_err());
        assert!(start.elapsed() < Duration::from_secs(1));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn writes_replaces_and_leaves_no_temporary_file() {
        let folder = std::env::temp_dir().join(format!("bar-files-{}", std::process::id()));
        let path = folder.join("deeper").join("state.toml");
        write_safely(&path, "one").unwrap();
        write_safely(&path, "two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        assert!(!path.with_extension("new").exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
