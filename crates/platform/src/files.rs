//! Small files that must survive a crash or a power cut.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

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

#[cfg(test)]
mod tests {
    use super::*;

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
