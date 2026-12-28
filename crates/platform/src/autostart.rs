//! The user's own `Run` and `RunOnce` registry keys. No administrator rights needed.

use bar_core::switch::AutostartEntry;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
    RegDeleteValueW, RegQueryValueExW,
};
use windows::core::PCWSTR;

use crate::registry::{Key, check};
use crate::{Result, wide};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKey {
    EveryLogin,
    NextLogin,
}

fn open(key: RunKey, rights: REG_SAM_FLAGS) -> Result<Key> {
    let path = match key {
        RunKey::EveryLogin => r"Software\Microsoft\Windows\CurrentVersion\Run",
        RunKey::NextLogin => r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
    };
    Key::open(path, rights)
}

pub fn read(key: RunKey, name: &str) -> Result<Option<AutostartEntry>> {
    let key = open(key, KEY_QUERY_VALUE)?;
    let wide_name = wide(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut buffer = vec![0u8; 4096];
    let mut length = buffer.len() as u32;
    // SAFETY: `buffer` is writable and `length` holds its size in bytes.
    let code = unsafe {
        RegQueryValueExW(
            key.raw(),
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(code, "reading a login entry")?;
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return Err(format!("the login entry {name} is not text"));
    }
    let units: Vec<u16> = buffer[..length as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    let value = String::from_utf16(&units).map_err(|_| "the login entry is damaged")?;
    Ok(Some(AutostartEntry { name: name.into(), value, expand: kind == REG_EXPAND_SZ }))
}

pub fn write(key: RunKey, entry: &AutostartEntry) -> Result<()> {
    let kind = if entry.expand { REG_EXPAND_SZ } else { REG_SZ };
    open(key, KEY_SET_VALUE)?.set_text(&entry.name, kind, &entry.value)
}

/// Removing an entry that isn't there is fine.
pub fn remove(key: RunKey, name: &str) -> Result<()> {
    let key = open(key, KEY_SET_VALUE)?;
    let name = wide(name);
    // SAFETY: `name` ends with a zero and lives through the call.
    match unsafe { RegDeleteValueW(key.raw(), PCWSTR(name.as_ptr())) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code, "removing a login entry"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes a harmless value to the RunOnce key and removes it again"]
    fn writes_reads_and_removes() {
        for expand in [false, true] {
            let entry = AutostartEntry {
                name: format!("bar-test-{}", std::process::id()),
                value: r#""C:\Windows\System32\where.exe" "a b" ä"#.into(),
                expand,
            };
            write(RunKey::NextLogin, &entry).unwrap();
            let read_back = read(RunKey::NextLogin, &entry.name);
            remove(RunKey::NextLogin, &entry.name).unwrap();
            assert_eq!(read_back, Ok(Some(entry.clone())));
            assert_eq!(read(RunKey::NextLogin, &entry.name), Ok(None));
            remove(RunKey::NextLogin, &entry.name).unwrap();
        }
    }
}
