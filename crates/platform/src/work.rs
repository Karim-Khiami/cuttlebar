//! Work that may have to wait for other programs or the disk, on two threads:
//! one starts and focuses apps, the other finds icons and recent files. If
//! Explorer hangs, the bar keeps moving.

use std::sync::mpsc::{Sender, channel};
use std::thread;

use bar_core::frame::Picture;
use bar_core::panel::RecentFile;
use bar_core::state::{Event, Request};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree, IDispatch,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{
    ADLT_RECENT, ApplicationDocumentLists, IApplicationDocumentLists, IShellBrowser,
    IShellDispatch2, IShellFolderViewDual, IShellItem, IShellItem2, IShellWindows,
    IUnknown_QueryService, SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SID_STopLevelBrowser,
    SIGDN, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVGIO_BACKGROUND, SWC_DESKTOP,
    SWFO_NEEDDISPATCH, ShellExecuteExW, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, GetLastActivePopup, IsIconic, PostMessageW, SC_CLOSE,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindowAsync,
    WM_SYSCOMMAND,
};
use windows::core::{BSTR, Interface, PCWSTR, PWSTR};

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
                    if let Err(why) = start(&target, "") {
                        log::write(&format!("starting {target}: {why}"));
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
                Request::Focus(window) => focus(window),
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
            Request::Start { .. } | Request::Edit(_) | Request::Show(_) => {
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
        Request::Load { app, target, app_id, window, size } => {
            let (picture, name) = find_icon(target.as_deref(), app_id.as_deref(), window, size);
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

/// Lets Explorer start it. An app that we start ourselves would be our child,
/// and ending the bar's process tree in Task Manager would end it too.
fn start(target: &str, args: &str) -> windows::core::Result<()> {
    // SAFETY: allows the next app to take the focus. Nothing else changes.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    start_through_explorer(target, args).or_else(|e| {
        log::write(&format!("Explorer didn't start it ({e}), so Tidebar does"));
        let (target, args) = (wide(target), wide(args));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            lpFile: PCWSTR(target.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: the structure has its size, and the text lives through the call.
        unsafe { ShellExecuteExW(&mut info) }
    })
}

/// The desktop is an Explorer window with a script object, and that object can
/// start things. This is the documented way to run something as Explorer does.
fn start_through_explorer(target: &str, args: &str) -> windows::core::Result<()> {
    const DESKTOP: i32 = 0; // CSIDL_DESKTOP
    let (nothing, mut window) = (VARIANT::default(), 0);
    // SAFETY: COM runs on this thread, and all values live through the calls.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(DESKTOP),
            &nothing,
            SWC_DESKTOP,
            &mut window,
            SWFO_NEEDDISPATCH,
        )?;
        let browser: IShellBrowser = IUnknown_QueryService(&desktop, &SID_STopLevelBrowser)?;
        let background: IDispatch =
            browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 =
            background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        shell.ShellExecute(
            &BSTR::from(target),
            &VARIANT::from(args),
            &nothing,
            &nothing,
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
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
    size: u32,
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
    (found.map(|p| picture::at_most(p, size * 2)), name)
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
