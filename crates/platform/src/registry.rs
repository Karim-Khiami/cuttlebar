//! The few keys below `HKEY_CURRENT_USER` that this app writes. None of them
//! needs administrator rights.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS,
    REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::{Result, wide};

pub(crate) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: `self` owns the key.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    /// Makes the key if it isn't there.
    pub(crate) fn open(path: &str, rights: REG_SAM_FLAGS) -> Result<Self> {
        let path = wide(path);
        let mut opened = HKEY::default();
        // SAFETY: `path` ends with a zero and `opened` is valid for writing.
        let code = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                rights,
                None,
                &mut opened,
                None,
            )
        };
        check(code, "opening a registry key").map(|()| Self(opened))
    }

    pub(crate) fn raw(&self) -> HKEY {
        self.0
    }

    pub(crate) fn set(&self, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<()> {
        let name = wide(name);
        // SAFETY: `name` ends with a zero, and the caller's bytes fit the kind.
        let code =
            unsafe { RegSetValueExW(self.0, PCWSTR(name.as_ptr()), None, kind, Some(bytes)) };
        check(code, "writing a registry value")
    }

    pub(crate) fn set_text(&self, name: &str, kind: REG_VALUE_TYPE, text: &str) -> Result<()> {
        let bytes: Vec<u8> = wide(text).iter().flat_map(|unit| unit.to_le_bytes()).collect();
        self.set(name, kind, &bytes)
    }
}

pub(crate) fn check(code: WIN32_ERROR, step: &str) -> Result<()> {
    if code == ERROR_SUCCESS {
        return Ok(());
    }
    Err(format!("{step}: {}", windows::core::Error::from_hresult(code.to_hresult())))
}

pub enum Value {
    Text(String),
    Number(u32),
}

/// Where Windows looks for the list of installed apps.
fn app_entry(id: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}")
}

/// Adds the app to Settings > Apps.
pub fn list_app(id: &str, values: &[(&str, Value)]) -> Result<()> {
    let key = Key::open(&app_entry(id), KEY_SET_VALUE)?;
    for (name, value) in values {
        match value {
            Value::Text(text) => key.set_text(name, REG_SZ, text)?,
            Value::Number(number) => key.set(name, REG_DWORD, &number.to_le_bytes())?,
        }
    }
    Ok(())
}

/// Removing an app that isn't listed is fine.
pub fn unlist_app(id: &str) -> Result<()> {
    if id.is_empty() {
        // Without a name, this would mean the whole list.
        return Err("the app needs an id".into());
    }
    let path = wide(&app_entry(id));
    // SAFETY: `path` ends with a zero and lives through the call.
    match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => check(code, "removing the app from the list"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_list_can_not_be_removed() {
        assert!(unlist_app("").is_err());
    }

    #[test]
    #[ignore = "lists a made-up app for a moment"]
    fn an_app_is_listed_and_unlisted() {
        let id = format!("bar-test-{}", std::process::id());
        let name = || Value::Text("Test".into());
        list_app(&id, &[("DisplayName", name()), ("EstimatedSize", Value::Number(7))]).unwrap();
        unlist_app(&id).unwrap();
        unlist_app(&id).unwrap();
    }
}
