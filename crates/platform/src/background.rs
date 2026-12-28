//! Programs with an icon next to the Windows clock.
//!
//! Windows gives those icons only to its own taskbar. A program that wants them
//! has to pretend to be the taskbar, and every other program then talks to it.
//! This one only reads the list that Windows keeps in the registry about every
//! program that ever had an icon, and shows those that run.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bar_core::quick::Background;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows::Win32::UI::Shell::{FOLDERID_Windows, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{GUID, PCWSTR, PWSTR, w};

use crate::look::text;
use crate::process::{self, Process};
use crate::{log, open_windows, work};

/// One program in the list.
struct Listed {
    exe: String,
    tooltip: String,
}

/// Those that run now, sorted by name.
pub fn programs() -> Vec<Background> {
    let mut listed: HashMap<String, Listed> = HashMap::new();
    for entry in list() {
        listed.entry(entry.exe.to_lowercase()).or_insert(entry);
    }
    let names: HashSet<String> = listed.keys().filter_map(|exe| file_name(exe)).collect();
    let own = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase());
    let windows = folder(&FOLDERID_Windows).unwrap_or_default().to_lowercase();
    let mut programs = Vec::new();
    for (pid, name) in process::all() {
        // Reading the path costs more, so most processes stop here.
        if !names.contains(&name.to_lowercase()) {
            continue;
        }
        let (path, app_id) = open_windows::program(pid);
        let key = path.to_lowercase();
        if own.as_ref().is_ok_and(|own| *own == key)
            || !windows.is_empty() && key.starts_with(&windows)
        {
            continue;
        }
        // Taken out, so a program with many processes is shown once.
        let Some(entry) = listed.remove(&key) else { continue };
        let first = entry.tooltip.lines().next().unwrap_or_default().trim().to_string();
        let name = work::description(&path)
            .or_else(|| Some(first).filter(|t| !t.is_empty()))
            .or_else(|| Some(Path::new(&path).file_stem()?.to_string_lossy().into_owned()));
        let open = app_id.map_or_else(|| path.clone(), |id| format!("shell:AppsFolder\\{id}"));
        programs.push(Background { name: name.unwrap_or_default(), exe: path, open });
    }
    programs.sort_by_key(|p| p.name.to_lowercase());
    programs
}

/// Ends all processes of one program from the list.
pub fn end(exe: &str) {
    for (process, _) in file_name(exe).iter().flat_map(|name| process::find(name)) {
        let same = |p: &Process| {
            let (path, _) = open_windows::program(p.identity.pid);
            path.eq_ignore_ascii_case(exe)
        };
        // Opened once more, this time with the right to end it.
        let ended = match Process::open(process.identity).filter(same) {
            Some(process) => process.terminate(1),
            None => Err("Windows doesn't let us end it".into()),
        };
        if let Err(why) = ended {
            log::write(&why);
        }
    }
}

/// Ends the processes that own these windows. Programs of Windows stay.
pub fn end_owners(windows: &[isize]) {
    let system = folder(&FOLDERID_Windows).unwrap_or_default().to_lowercase();
    let mut owners: Vec<u32> = windows.iter().map(|w| open_windows::owner(*w)).collect();
    owners.sort_unstable();
    owners.dedup();
    for pid in owners {
        if pid == 0 || pid == std::process::id() || system.is_empty() {
            continue;
        }
        let (path, _) = open_windows::program(pid);
        if path.is_empty() || path.to_lowercase().starts_with(&system) {
            log::write("this program belongs to Windows, so it isn't ended");
            continue;
        }
        let ended = Process::by_number(pid).map(|p| p.terminate(1));
        if let Err(why) = ended.unwrap_or_else(|| Err("Windows doesn't let us end it".into())) {
            log::write(&why);
        }
    }
}

fn file_name(path: &str) -> Option<String> {
    Some(Path::new(path).file_name()?.to_string_lossy().into_owned())
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key is open and closed only here.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn list() -> Vec<Listed> {
    let mut key = HKEY::default();
    // SAFETY: the name is a constant, and `key` is valid for writing.
    let opened = unsafe {
        let name = w!(r"Control Panel\NotifyIconSettings");
        RegOpenKeyExW(HKEY_CURRENT_USER, name, None, KEY_READ, &mut key)
    };
    if opened != ERROR_SUCCESS {
        log::write(&format!("the list of background programs: {opened:?}"));
        return vec![];
    }
    let key = Key(key);
    let mut listed = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let place = Some(PWSTR(name.as_mut_ptr()));
        // SAFETY: the key is open, and `length` holds the size of the buffer.
        let found =
            unsafe { RegEnumKeyExW(key.0, index, place, &mut length, None, None, None, None) };
        if found != ERROR_SUCCESS {
            break;
        }
        let read = |value| read_text(&key, PCWSTR(name.as_ptr()), value);
        if let Some(exe) = read(w!("ExecutablePath")).and_then(|path| full_path(&path)) {
            listed.push(Listed { exe, tooltip: read(w!("InitialTooltip")).unwrap_or_default() });
        }
    }
    listed
}

fn read_text(key: &Key, entry: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let place = Some((&raw mut buffer).cast());
    // SAFETY: the names end with a zero, and `size` is the size of the buffer.
    let read =
        unsafe { RegGetValueW(key.0, entry, value, RRF_RT_REG_SZ, None, place, Some(&mut size)) };
    (read == ERROR_SUCCESS).then(|| text(&buffer)).filter(|t| !t.is_empty())
}

/// Paths can begin with the id of a folder, like `{6D80...}\App\app.exe`.
fn full_path(path: &str) -> Option<String> {
    let Some((id, rest)) = path.strip_prefix('{').and_then(|p| p.split_once('}')) else {
        return Some(path.to_string());
    };
    let id = GUID::try_from(id).ok()?;
    Some(format!("{}{rest}", folder(&id)?))
}

fn folder(id: &GUID) -> Option<String> {
    // SAFETY: the text is copied and then freed once.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let copy = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        copy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_a_folder_id_become_normal_ones() {
        assert_eq!(full_path(r"C:\a\b.exe").as_deref(), Some(r"C:\a\b.exe"));
        let windows = full_path(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\explorer.exe").unwrap();
        assert!(Path::new(&windows).is_file(), "{windows}");
        assert_eq!(full_path(r"{nonsense}\a.exe"), None);
    }

    #[test]
    #[ignore = "depends on this PC, prints what it finds"]
    fn finds_programs() {
        let _com = crate::com::Com::start_free();
        for program in programs() {
            println!("{program:?}");
        }
    }
}
