//! What Start shows: the list of all apps, files by their name, and pictures.

use std::sync::mpsc::{Sender, channel};
use std::thread;

use bar_core::search::Entry;
use bar_core::state::{Event, Request};
use windows::Storage::Search::{FolderDepth, IndexerOption, QueryOptions};
use windows::Storage::{StorageFolder, StorageItemTypes};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, ILFree, IShellItem2, SHOpenFolderAndSelectItems,
    SHParseDisplayName, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::{HSTRING, Interface, PCWSTR};

use crate::com::Com;
use crate::window::Notifier;
use crate::work::{item_name, shell_item, take};
use crate::{icons, log, wide};

/// Every entry of the Start menu, including the apps from the Store.
pub fn apps() -> windows::core::Result<Vec<Entry>> {
    let Some(folder) = shell_item("shell:AppsFolder") else { return Ok(vec![]) };
    let mut apps = Vec::new();
    let host = host_key();
    // SAFETY: COM runs on this thread, and all objects are alive.
    unsafe {
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            items.Next(&mut next, None)?;
            let [Some(item)] = next else { break };
            let name = item_name(&item, SIGDN_NORMALDISPLAY);
            let id = item_name(&item, SIGDN_PARENTRELATIVEPARSING);
            let (Some(name), Some(id)) = (name, id) else { continue };
            // Removing programs has its place in the Windows settings.
            if name.to_lowercase().starts_with("uninstall") {
                continue;
            }
            let program = item.cast::<IShellItem2>()?.GetString(&PKEY_Link_TargetParsingPath);
            let exe = program.ok().and_then(|p| take(p));
            let exe = exe.filter(|e| e.to_lowercase().ends_with(".exe"));
            let host = host.and_then(|key| item.cast::<IShellItem2>().ok()?.GetUInt32(&key).ok());
            let mut app = Entry::app(name, &id, exe);
            app.admin |= host == Some(FULL_TRUST);
            apps.push(app);
        }
    }
    Ok(apps)
}

/// Apps from the Store come in two kinds. The older one lives in a sandbox, where
/// administrator rights don't exist. The other one is a normal program in a
/// package, and only for those Windows has "Run as administrator" in its menu.
const FULL_TRUST: u32 = 2;

/// The property that tells the two kinds apart.
fn host_key() -> Option<PROPERTYKEY> {
    let name = wide("System.AppUserModel.HostEnvironment");
    let mut key = PROPERTYKEY::default();
    // SAFETY: the name ends with a zero, and `key` is valid for writing.
    unsafe { PSGetPropertyKeyFromName(PCWSTR(name.as_ptr()), &mut key) }.ok()?;
    Some(key)
}

/// Files and folders in the user's own folder. Only the index that Windows keeps
/// is asked, so no disk has to be searched.
pub fn files(text: &str) -> windows::core::Result<Vec<Entry>> {
    const MOST: u32 = 12;
    let home = std::env::var_os("USERPROFILE").unwrap_or_default();
    let home = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(home.as_os_str()))?.join()?;
    let options = QueryOptions::new()?;
    options.SetFolderDepth(FolderDepth::Deep)?;
    options.SetIndexerOption(IndexerOption::OnlyUseIndexerAndOptimizeForIndexedProperties)?;
    // Each word must start a word of the name. Quotes would end the text.
    let words = text.split_whitespace().map(|w| w.replace(['"', '\\'], ""));
    let filter: Vec<_> = words
        .filter(|w| !w.is_empty())
        .map(|w| format!("System.ItemNameDisplay:$<\"{w}\""))
        .collect();
    options.SetApplicationSearchFilter(&HSTRING::from(filter.join(" AND ")))?;
    let items = home.CreateItemQueryWithOptions(&options)?.GetItemsAsync(0, MOST)?.join()?;
    let mut found = Vec::new();
    for item in items {
        let folder = item.IsOfType(StorageItemTypes::Folder)?;
        let (name, path) = (item.Name()?.to_string_lossy(), item.Path()?.to_string_lossy());
        if !path.is_empty() {
            found.push(Entry::file(name, path, folder));
        }
    }
    Ok(found)
}

/// A thread for searches and large pictures. While the user types, only the
/// last question of each kind counts.
pub(crate) fn start(notifier: Notifier) -> Sender<Request> {
    let (sender, requests) = channel();
    thread::spawn(move || {
        let _com = match Com::start_free() {
            Ok(com) => com,
            Err(why) => return log::write(&why),
        };
        while let Ok(first) = requests.recv() {
            let (mut find, mut picture) = (None, None);
            for request in std::iter::once(first).chain(requests.try_iter()) {
                match request {
                    Request::Find(text) => find = Some(text),
                    Request::Picture { open, size, .. } => {
                        // One that is skipped can be asked for again.
                        if let Some((open, _)) = picture.replace((open, size)) {
                            notifier.send(Event::Pictured { open, big: true, picture: None });
                        }
                    }
                    _ => {}
                }
            }
            if let Some(text) = find {
                let files = files(&text).unwrap_or_else(|e| {
                    log::write(&format!("searching for files: {e}"));
                    Vec::new()
                });
                notifier.send(Event::Found { text, files });
            }
            if let Some((open, size)) = picture {
                let picture = icons::preview(&open, size);
                notifier.send(Event::Pictured { open, big: true, picture });
            }
        }
    });
    sender
}

/// Opens the folder of a file with the file selected.
pub(crate) fn show(path: &str) -> windows::core::Result<()> {
    let path = wide(path);
    let mut place = std::ptr::null_mut();
    // SAFETY: COM runs on this thread. The list is freed after its only use.
    // Without a selection, the function selects the item itself in its folder.
    unsafe {
        SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut place, 0, None)?;
        let done = SHOpenFolderAndSelectItems(place, None, 0);
        ILFree(Some(place));
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the Start menu of this PC"]
    fn the_app_list_has_the_usual_apps() {
        let _com = Com::start().unwrap();
        let start = std::time::Instant::now();
        let apps = apps().unwrap();
        println!("{} apps in {:?}", apps.len(), start.elapsed());
        println!("{} of them have a program", apps.iter().filter(|a| a.exe.is_some()).count());
        assert!(apps.len() > 20);
        // The two kinds of apps from the Store, and a program of Windows.
        let admin = |part: &str| apps.iter().find(|a| a.open.contains(part)).map(|a| a.admin);
        assert_eq!(admin("Microsoft.WindowsCalculator"), Some(false));
        assert_eq!(admin("Microsoft.WindowsNotepad"), Some(true));
        assert_eq!(admin("Microsoft.Windows.Explorer"), Some(false));
        println!("{} of them can be administrator", apps.iter().filter(|a| a.admin).count());
    }

    #[test]
    #[ignore = "asks the search index of this PC"]
    fn the_index_answers_a_plain_program() {
        let _com = Com::start_free().unwrap();
        for text in ["taskbar-app", "taskbar prompt", "windows"] {
            let start = std::time::Instant::now();
            let files = files(text).unwrap();
            println!("{text}: {} files in {:?}", files.len(), start.elapsed());
        }
        let found = files("taskbar-app").unwrap();
        assert!(found.iter().any(|f| f.name == "taskbar-app-prompt.md"), "{}", found.len());
    }
}
