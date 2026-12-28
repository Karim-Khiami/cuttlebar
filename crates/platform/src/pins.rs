//! The apps that are pinned to the taskbar of Windows. They are only read.

use bar_core::apps::{Pin, names_a_profile, windows_pins};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_Link_Arguments, PKEY_Link_TargetParsingPath,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, SHCreateItemFromIDList, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_NORMALDISPLAY,
};
use windows::core::{Interface, w};

use crate::com::Com;
use crate::log;
use crate::work::{item_name, shell_item, take};

/// The id of File Explorer. Its shortcut names no program.
const EXPLORER: &str = "Microsoft.Windows.Explorer";

/// In the order of the taskbar. Empty if Windows keeps them in another way one
/// day.
pub fn of_windows() -> Vec<Pin> {
    // A thread of its own, because COM is set up per thread.
    let read = || {
        let _com = Com::start().map_err(|why| log::write(&why)).ok()?;
        let list = list()?;
        let entries = windows_pins(&list);
        let pins: Vec<_> = entries.iter().filter_map(|path| pin(path)).collect();
        log::write(&format!("{} of {} pins of Windows taken over", pins.len(), entries.len()));
        Some(pins)
    };
    std::thread::spawn(read).join().ok().flatten().unwrap_or_default()
}

fn list() -> Option<Vec<u8>> {
    let mut list = vec![0u8; 1 << 20];
    let mut size = list.len() as u32;
    // SAFETY: the names end with a zero, and `size` is the size of the buffer.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband"),
            w!("Favorites"),
            RRF_RT_REG_BINARY,
            None,
            Some(list.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    list.truncate(size as usize);
    (read == ERROR_SUCCESS).then_some(list)
}

/// `path` is one that `windows_pins` has checked.
fn pin(path: &[u8]) -> Option<Pin> {
    // SAFETY: COM runs on this thread. All lengths in the path were checked, it
    // ends with a zero, and Windows copies what it needs.
    let item: IShellItem =
        unsafe { SHCreateItemFromIDList(path.as_ptr().cast::<ITEMIDLIST>()) }.ok()?;
    let name = item_name(&item, SIGDN_NORMALDISPLAY)?;
    // The file of the shortcut, or the id of an app from the Store.
    let place = item_name(&item, SIGDN_DESKTOPABSOLUTEPARSING)?;
    let more: IShellItem2 = item.cast().ok()?;
    let text = |key| {
        // SAFETY: the item is alive, and `take` frees the text.
        let text = unsafe { more.GetString(key).ok().and_then(|text| take(text)) };
        text.filter(|text| !text.is_empty())
    };
    let is_file = std::path::Path::new(&place).is_file();
    let app_id = text(&PKEY_AppUserModel_ID).or_else(|| (!is_file).then(|| place.clone()));
    let mut exe = text(&PKEY_Link_TargetParsingPath).filter(|e| e.to_lowercase().ends_with(".exe"));
    if app_id.as_deref() == Some(EXPLORER) {
        exe = std::env::var("WINDIR").ok().map(|windows| format!(r"{windows}\explorer.exe"));
    }
    // A pinned profile of a browser. The entry in the list of all apps would open
    // the one that was used last.
    if let (Some(open), Some(args)) = (&exe, text(&PKEY_Link_Arguments))
        && names_a_profile(&args)
    {
        // Windows keeps the shortcut as long as it is pinned there. If it goes,
        // the icon of the program takes its place.
        let icon = is_file.then_some(place);
        let open = open.clone();
        return Some(Pin { name, open, args, app_id, exe, icon, inside: vec![] });
    }
    // Windows deletes the shortcut when the app is unpinned there. The entry in
    // the list of all apps stays, so that one is better.
    let listed = app_id.as_ref().map(|id| format!(r"shell:AppsFolder\{id}"));
    let open = match listed.filter(|entry| shell_item(entry).is_some()) {
        Some(entry) => entry,
        None if is_file => place,
        None => return None, // The app isn't there any more.
    };
    Some(Pin { name, open, app_id, exe, ..Pin::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads what is pinned on this PC"]
    fn every_pin_can_be_opened() {
        let list = list().unwrap();
        let (entries, pins) = (windows_pins(&list), of_windows());
        println!("{}", bar_core::apps::pins_to_text(&pins));
        assert_eq!(pins.len(), entries.len());
        let _com = Com::start().unwrap();
        for pin in pins {
            assert!(shell_item(&pin.open).is_some(), "{}", pin.name);
            assert!(pin.app_id.is_some() || pin.exe.is_some(), "{}", pin.name);
        }
    }
}
