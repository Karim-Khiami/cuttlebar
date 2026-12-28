//! Work that may have to wait for other programs or the disk, on two threads:
//! one starts and focuses apps, the other finds icons and recent files. If
//! Explorer hangs, the bar keeps moving.

use std::sync::mpsc::{Sender, channel};
use std::thread;

use bar_core::app::APP_NAME;
use bar_core::apps::Launch;
use bar_core::frame::Picture;
use bar_core::panel::RecentFile;
use bar_core::state::{Event, Request};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree, IDispatch,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{
    ADLT_RECENT, ApplicationDocumentLists, FolderItem, IApplicationDocumentLists, IShellBrowser,
    IShellDispatch2, IShellFolderViewDual, IShellItem, IShellItem2, IShellWindows,
    IUnknown_QueryService, SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SID_STopLevelBrowser,
    SIGDN, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_BACKGROUND, SWC_DESKTOP,
    SWFO_NEEDDISPATCH, ShellExecuteExW, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GWL_EXSTYLE, GetLastActivePopup, GetWindowLongPtrW,
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, PostMessageW, SC_CLOSE, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindowAsync, WM_SYSCOMMAND, WS_EX_TOPMOST,
};
use windows::core::{BSTR, Error, Interface, PCWSTR, PWSTR};

use crate::com::Com;
use crate::window::Notifier;
use crate::{background, find, icons, log, picture, wide};

pub struct Workers {
    hands: Sender<Request>,
    eyes: Sender<Request>,
    finder: Sender<Request>,
}

impl Workers {
    pub fn start(notifier: Notifier) -> Self {
        Self {
            hands: spawn(notifier.clone(), |request, notifier| match request {
                Request::Start { app, target } => {
                    if let Err(why) = start(&target.open, &target.args) {
                        log::write(&format!("starting {}: {why}", target.open));
                        if let Some(app) = app {
                            notifier.send(Event::NotStarted(app));
                        }
                    }
                }
                Request::Edit(file) => {
                    if let Err(why) = start("notepad.exe", &format!("\"{file}\"")) {
                        log::write(&format!("opening {file}: {why}"));
                    }
                }
                Request::Elevate(target) => aside(move || {
                    // "No" to the question of Windows is an error here too.
                    if let Err(why) = start_as_admin(&target) {
                        let open = target.open;
                        log::write(&format!("starting {open} as administrator: {why}"));
                    }
                }),
                Request::Properties(file) => aside(move || {
                    if let Err(why) = show_properties(&file) {
                        log::write(&format!("the properties of {file}: {why}"));
                    }
                }),
                Request::Focus(window) => focus(window),
                Request::Raise(window) => raise(window),
                Request::Minimize(window) => {
                    // SAFETY: works for any window. "Async" doesn't wait for it.
                    let _ = unsafe { ShowWindowAsync(raw(window), SW_MINIMIZE) };
                }
                Request::Maximize(window) => {
                    // SAFETY: as above.
                    let _ = unsafe { ShowWindowAsync(raw(window), SW_MAXIMIZE) };
                }
                Request::Restore(window) => {
                    // SAFETY: as above.
                    let _ = unsafe { ShowWindowAsync(raw(window), SW_RESTORE) };
                }
                Request::Close(windows) => windows.into_iter().for_each(close),
                Request::End(windows) => background::end_owners(&windows),
                Request::Show(path) => {
                    if let Err(e) = find::show(&path) {
                        log::write(&format!("showing {path}: {e}"));
                    }
                }
                _ => {}
            }),
            eyes: spawn(notifier.clone(), |request, notifier| {
                if let Some(answer) = look_up(request) {
                    notifier.send(answer);
                }
            }),
            finder: find::start(notifier),
        }
    }

    pub fn ask(&self, request: Request) {
        let worker = match request {
            Request::Find(_) | Request::Picture { big: true, .. } => &self.finder,
            Request::Load { .. }
            | Request::Recent { .. }
            | Request::Apps
            | Request::Picture { .. } => &self.eyes,
            Request::Start { .. }
            | Request::Edit(_)
            | Request::Show(_)
            | Request::Elevate(_)
            | Request::Properties(_) => {
                // Right away, because we may lose this right in a moment.
                // SAFETY: allows the next app to take the focus.
                let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                &self.hands
            }
            _ => &self.hands,
        };
        if worker.send(request).is_err() {
            log::write("a worker thread is gone");
        }
    }
}

/// Finds what a request asks for. COM must be running on this thread.
pub fn look_up(request: Request) -> Option<Event> {
    match request {
        Request::Load { app, target, icon, app_id, window, size } => {
            let own = icon.as_deref().and_then(icons::of_place);
            let (picture, name) = find_icon(target.as_deref(), app_id.as_deref(), window);
            let picture = own.or(picture).map(|p| picture::at_most(p, size * 2));
            Some(Event::Loaded { app, picture, name })
        }
        Request::Recent { app, app_id } => {
            Some(Event::Recent { app, files: recent(&app_id).unwrap_or_default() })
        }
        Request::Apps => match find::apps() {
            Ok(apps) => Some(Event::Apps(apps)),
            Err(e) => {
                log::write(&format!("reading the apps: {e}"));
                None
            }
        },
        Request::Picture { open, big: true, size } => {
            Some(Event::Pictured { picture: icons::preview(&open, size), open, big: true })
        }
        Request::Picture { open, big: false, size } => {
            let picture = icons::of_item(&open).map(|p| picture::at_most(p, size));
            Some(Event::Pictured { open, big: false, picture })
        }
        Request::Find(text) => {
            let files = find::files(&text).unwrap_or_default();
            Some(Event::Found { text, files })
        }
        _ => None,
    }
}

/// The thread ends when `Workers` is dropped.
fn spawn(notifier: Notifier, work: fn(Request, &Notifier)) -> Sender<Request> {
    let (sender, requests) = channel();
    thread::spawn(move || {
        let _com = match Com::start() {
            Ok(com) => com,
            Err(why) => return log::write(&why),
        };
        while let Ok(request) = requests.recv() {
            work(request, &notifier);
        }
    });
    sender
}

fn raw(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn focus(window: isize) {
    let window = raw(window);
    // SAFETY: all calls work for any window, also for one that is gone. Windows
    // allows the change of focus because our window got the click.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        // An app that shows a question wants the focus there.
        if !SetForegroundWindow(GetLastActivePopup(window)).as_bool() {
            log::write("Windows didn't let the bar change the focus");
        }
    }
}

/// While something is dragged, the mouse belongs to the program that it comes
/// from. Windows doesn't let anybody else change the focus then, so the window
/// only comes to the top of the others. It gets the focus when something is
/// dropped there.
fn raise(window: isize) {
    let window = raw(window);
    // SAFETY: all calls work for any window, also for one that is gone, and don't
    // wait for it.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
        }
        let above_all = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if above_all {
            return;
        }
        // The plain way, `HWND_TOP`, does nothing for a program in the background.
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
            if let Err(e) = SetWindowPos(window, Some(place), 0, 0, 0, 0, how) {
                log::write(&format!("bringing a window up: {e}"));
            }
        }
    }
}

/// Like the X in the title bar, so the app can still ask about unsaved work.
fn close(window: isize) {
    // SAFETY: works for any window, and doesn't wait for it.
    let sent = unsafe {
        PostMessageW(Some(raw(window)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0))
    };
    if let Err(e) = sent {
        log::write(&format!("closing a window: {e}"));
    }
}

/// For what Explorer only answers after the user has. The other clicks on the bar
/// must not wait for that.
fn aside(work: impl FnOnce() + Send + 'static) {
    thread::spawn(move || match Com::start() {
        Ok(_com) => work(),
        Err(why) => log::write(&why),
    });
}

/// Lets Explorer start it. An app that we start ourselves would be our child,
/// and ending the bar's process tree in Task Manager would end it too.
fn start(target: &str, args: &str) -> windows::core::Result<()> {
    // SAFETY: allows the next app to take the focus. Nothing else changes.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    start_through_explorer(target, args).or_else(|e| {
        log::write(&format!("Explorer didn't start it ({e}), so {APP_NAME} does"));
        start_ourselves(target, args, None)
    })
}

/// Windows then asks the user, on a screen that no program can reach. The bar
/// itself never gets more rights.
fn start_as_admin(target: &Launch) -> windows::core::Result<()> {
    const VERB: &str = "runas";
    let Launch { open: target, args } = target;
    // SAFETY: as in `start`.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    if !args.is_empty() {
        // The command of the right-click menu knows no arguments.
        return start_ourselves(target, args, Some(VERB));
    }
    match item_in_explorer(target) {
        // An error can be a "No" here, so nobody asks again.
        // SAFETY: COM runs on this thread, and the text lives through the call.
        Ok(item) => unsafe { item.InvokeVerb(&VARIANT::from(VERB)) },
        Err(e) => {
            log::write(&format!("Explorer doesn't find it ({e}), so {APP_NAME} asks Windows"));
            start_ourselves(target, "", Some(VERB))
        }
    }
}

/// Opens the window with everything about a file. It belongs to Explorer, so it
/// stays when the bar ends.
fn show_properties(file: &str) -> windows::core::Result<()> {
    let item = item_in_explorer(file)?;
    // SAFETY: COM runs on this thread, and all values live through the calls.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        item.InvokeVerb(&VARIANT::from("properties"))
    }
}

/// An app or a file, the way Explorer has it in its window. It knows all commands
/// of its right-click menu. `ShellExecute` only knows some of them.
fn item_in_explorer(target: &str) -> windows::core::Result<FolderItem> {
    let (folder, name) = folder_and_name(target)
        .ok_or_else(|| Error::from_hresult(ERROR_FILE_NOT_FOUND.to_hresult()))?;
    // SAFETY: COM runs on this thread, and all values live through the calls.
    unsafe {
        let folder = explorer()?.NameSpace(&VARIANT::from(folder.as_str()))?;
        folder.ParseName(&BSTR::from(name))
    }
}

fn folder_and_name(target: &str) -> Option<(String, &str)> {
    const APPS: &str = r"shell:AppsFolder";
    // The name of an app can have a backslash in it.
    if let Some(name) = target.strip_prefix(APPS) {
        return Some((APPS.into(), name.strip_prefix('\\')?));
    }
    let (folder, name) = target.rsplit_once('\\')?;
    // "C:" alone would be the current folder on that disk.
    let root = if folder.ends_with(':') { "\\" } else { "" };
    Some((format!("{folder}{root}"), name))
}

fn start_through_explorer(target: &str, args: &str) -> windows::core::Result<()> {
    let nothing = VARIANT::default();
    // SAFETY: COM runs on this thread, and all values live through the call.
    unsafe {
        explorer()?.ShellExecute(
            &BSTR::from(target),
            &VARIANT::from(args),
            &nothing,
            &nothing,
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}

fn start_ourselves(target: &str, args: &str, verb: Option<&str>) -> windows::core::Result<()> {
    let (target, args, verb) = (wide(target), wide(args), verb.map(wide));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: verb.as_ref().map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        lpFile: PCWSTR(target.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the structure has its size, and the text lives through the call.
    unsafe { ShellExecuteExW(&mut info) }
}

/// The desktop is an Explorer window with a script object, and that object can
/// start things. This is the documented way to run something as Explorer does.
fn explorer() -> windows::core::Result<IShellDispatch2> {
    const DESKTOP: i32 = 0; // CSIDL_DESKTOP
    let mut window = 0;
    // SAFETY: COM runs on this thread, and all values live through the calls.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(DESKTOP),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut window,
            SWFO_NEEDDISPATCH,
        )?;
        let browser: IShellBrowser = IUnknown_QueryService(&desktop, &SID_STopLevelBrowser)?;
        let background: IDispatch =
            browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        background.cast::<IShellFolderViewDual>()?.Application()?.cast()
    }
}

/// # Safety
/// `text` must come from a call that hands over ownership.
pub(crate) unsafe fn take(text: PWSTR) -> Option<String> {
    // SAFETY: the text ends with a zero, is copied and then freed once.
    unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

pub(crate) fn item_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the item is alive, and `take` frees the text.
    unsafe { take(item.GetDisplayName(kind).ok()?) }
}

pub(crate) fn shell_item(name: &str) -> Option<IShellItem> {
    let name = wide(name);
    // SAFETY: COM runs on this thread, and the name lives through the call.
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()
}

/// The best picture and name for an app.
fn find_icon(
    target: Option<&str>,
    app_id: Option<&str>,
    window: isize,
) -> (Option<Picture>, Option<String>) {
    // Every app in the Start menu is an item in this folder.
    let entry = app_id.map(|id| format!("shell:AppsFolder\\{id}"));
    let listed = entry.as_deref().and_then(shell_item);
    let name = listed.as_ref().and_then(|item| item_name(item, SIGDN_NORMALDISPLAY));
    let name = name.or_else(|| description(target?));

    // A shortcut can have an icon that the user has chosen, so it goes first.
    let shortcut = target.filter(|t| t.to_lowercase().ends_with(".lnk"));
    let entry = entry.filter(|_| listed.is_some());
    // An app with an own id but no entry shares its program with others, like a
    // web app in a browser. Then only its window knows the right icon.
    let own = app_id.is_some() && entry.is_none();
    let load = icons::of_item;
    let found = shortcut
        .and_then(load)
        .or_else(|| entry.as_deref().and_then(load))
        .or_else(|| own.then(|| icons::of_window(window))?)
        .or_else(|| target.and_then(load))
        .or_else(|| icons::of_window(window));
    (found, name)
}

/// What the program calls itself, such as "Notepad++" for `notepad++.exe`.
pub(crate) fn description(program: &str) -> Option<String> {
    let item: IShellItem2 = shell_item(program)?.cast().ok()?;
    // SAFETY: the item is alive, and `take` frees the text.
    let name = unsafe { take(item.GetString(&PKEY_FileDescription).ok()?) }?;
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

/// Windows' own list, the one in the taskbar's right-click menu.
fn recent(app_id: &str) -> windows::core::Result<Vec<RecentFile>> {
    let id = wide(app_id);
    let mut files = Vec::new();
    // SAFETY: COM runs on this thread, and the id lives through the call.
    unsafe {
        let lists: IApplicationDocumentLists =
            CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(PCWSTR(id.as_ptr()))?;
        let list: IObjectArray = lists.GetList(ADLT_RECENT, 8)?;
        for index in 0..list.GetCount()? {
            // The list can also have links, which aren't files.
            let Ok(item) = list.GetAt::<IShellItem>(index) else { continue };
            let name = item_name(&item, SIGDN_NORMALDISPLAY);
            if let (Some(name), Some(path)) = (name, item_name(&item, SIGDN_FILESYSPATH)) {
                files.push(RecentFile { name, path });
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

    use super::*;

    #[test]
    fn a_target_is_in_a_folder() {
        let of = |target| folder_and_name(target).map(|(folder, name)| (folder, name.to_string()));
        let pair = |folder: &str, name: &str| Some((folder.to_string(), name.to_string()));
        assert_eq!(of(r"C:\a b\c.exe"), pair(r"C:\a b", "c.exe"));
        assert_eq!(of(r"C:\c.exe"), pair(r"C:\", "c.exe"));
        assert_eq!(of(r"shell:AppsFolder\A_1!App"), pair("shell:AppsFolder", "A_1!App"));
        assert_eq!(of(r"shell:AppsFolder\{1}\c.exe"), pair("shell:AppsFolder", r"{1}\c.exe"));
        assert_eq!(of("c.exe"), None);
    }

    #[test]
    #[ignore = "asks Explorer for every app"]
    fn explorer_can_run_every_app_as_administrator_that_we_say() {
        let _com = Com::start().unwrap();
        let Some(Event::Apps(apps)) = look_up(Request::Apps) else { panic!("no apps") };
        let mut count = 0;
        for app in apps.iter().filter(|app| app.admin) {
            let item = item_in_explorer(&app.open).unwrap_or_else(|e| panic!("{}: {e}", app.open));
            // SAFETY: COM runs on this thread.
            assert_eq!(unsafe { item.Name() }.unwrap(), app.name.as_str());
            count += 1;
        }
        println!("{count} of {} apps", apps.len());
        assert!(count > 5);
    }

    #[test]
    #[ignore = "opens the properties of a file of its own for a moment"]
    fn explorer_shows_the_properties_of_a_file() {
        let _com = Com::start().unwrap();
        let name = format!("bar-properties-{}.txt", std::process::id());
        let file = std::env::temp_dir().join(&name);
        std::fs::write(&file, "test").unwrap();
        let path = file.to_string_lossy().into_owned();
        let (sender, done) = channel();
        // On its own thread, so a message of Windows can't stop the test.
        aside(move || sender.send(show_properties(&path)).unwrap());
        // Windows may be set to hide the ending of a name.
        let shown = shell_item(&file.to_string_lossy());
        let shown = shown.and_then(|item| item_name(&item, SIGDN_NORMALDISPLAY)).unwrap();
        let title = wide(&format!("{shown} Properties"));
        let window = (0..80).find_map(|_| {
            thread::sleep(Duration::from_millis(100));
            // SAFETY: the title ends with a zero and lives through the call.
            unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) }.ok()
        });
        if let Some(window) = window {
            close(window.0 as isize);
        }
        std::fs::remove_file(&file).unwrap();
        println!("the call ended with {:?}", done.recv_timeout(Duration::from_secs(3)));
        assert!(window.is_some(), "the window didn't open");
    }
}
