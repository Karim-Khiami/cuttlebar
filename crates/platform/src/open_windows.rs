//! Which windows are open and which one is in front.
//!
//! A thread of its own listens to Windows' accessibility events. They arrive as
//! messages, so nothing is loaded into other programs. The thread reads the
//! list again only after something relevant has happened.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::thread;

use bar_core::apps::{Relaunch, WindowInfo};
use bar_core::layout::{PixelRect, to_pixels};
use bar_core::screen::Front;
use bar_core::state::Event;
use bar_core::titles::Can;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    QUNS_RUNNING_D3D_FULL_SCREEN, SHLoadIndirectString, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ANIMATIONINFO, DefWindowProcW, DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, EnumWindows,
    GA_ROOT, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, HSHELL_GETMINRECT, HSHELL_HIGHBIT, HSHELL_REDRAW,
    InternalGetWindowText, IsIconic, IsWindowVisible, IsZoomed, KillTimer, MSG, OBJID_WINDOW,
    PostMessageW, RegisterShellHookWindow, RegisterWindowMessageW, SHELLHOOKINFO, SPI_GETANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, SystemParametersInfoW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_TIMER, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use crate::com::Com;
use crate::look::text;
use crate::window::{Notifier, hidden};
use crate::work::take;
use crate::{Handle, Result, log, monitor, process, wide};

const TIMER_LIST: usize = 1;
const TIMER_FRONT: usize = 2;
const TIMER_TITLE: usize = 3;
const TIMER_SETTLED: usize = 4;
/// Opening one app causes a burst of events. One look afterwards is enough.
const LIST_DELAY_MS: u32 = 40;
const FRONT_DELAY_MS: u32 = 80;
/// While Windows animates a window, it still reports the old edges. So there is
/// a second look when that is over.
const SETTLED_DELAY_MS: u32 = 400;
/// Some programs count something in their title.
const TITLE_DELAY_MS: u32 = 700;
const WM_READ_AGAIN: u32 = WM_APP + 1;
/// Winuser.h: HSHELL_REDRAW with the high bit means that the window flashes.
const HSHELL_FLASH: u32 = HSHELL_REDRAW | HSHELL_HIGHBIT;

static WATCHER: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

struct Watch {
    window: HWND,
    notifier: Notifier,
    /// The window used last comes first.
    order: Vec<isize>,
    calling: Vec<isize>,
    /// Program and own id by process, as long as one of its windows is open.
    programs: HashMap<u32, (String, Option<String>)>,
    sent: Vec<WindowInfo>,
    sent_front: Option<Front>,
    /// The user is moving the window in front, or changing its size.
    moving: bool,
    /// Which window was looked at last, and does it belong to a program with
    /// administrator rights?
    above: (isize, bool),
    /// Its title has changed, and will be read soon.
    renamed: bool,
    /// Follows the window in front while it moves or changes size.
    follow: Option<(u32, HWINEVENTHOOK)>,
}

/// Starts the thread. It sends the list and the window in front right away, and
/// again after every change.
pub fn watch(notifier: Notifier) {
    thread::spawn(move || {
        if let Err(why) = run(notifier) {
            log::write(&format!("watching windows: {why}"));
        }
    });
}

/// Where each window goes when it is minimized, in pixels.
static PLACES: Mutex<Vec<(isize, PixelRect)>> = Mutex::new(Vec::new());

pub fn set_places(places: Vec<(isize, PixelRect)>) {
    *PLACES.lock().unwrap_or_else(|e| e.into_inner()) = places;
}

/// The user can switch this animation off, and so can another shell.
fn minimizing_is_animated() -> bool {
    let size = size_of::<ANIMATIONINFO>() as u32;
    let mut info = ANIMATIONINFO { cbSize: size, ..Default::default() };
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: `info` is valid for writing and has its size filled in.
    let known = unsafe {
        SystemParametersInfoW(SPI_GETANIMATION, size, Some((&raw mut info).cast()), none)
    };
    known.is_err() || info.iMinAnimate != 0
}

/// The message with the news for a shell. Its number is different on every PC.
fn is_shell_message(message: u32) -> bool {
    static NUMBER: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name is a constant that ends with a zero.
    message == *NUMBER.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Asks the thread for a fresh list, with today's titles.
pub fn read_again() {
    let window = HWND(WATCHER.load(Ordering::Acquire) as *mut _);
    if !window.is_invalid() {
        // SAFETY: posting to a window of any thread is allowed.
        let _ = unsafe { PostMessageW(Some(window), WM_READ_AGAIN, WPARAM(0), LPARAM(0)) };
    }
}

fn run(notifier: Notifier) -> Result<()> {
    let _com = Com::start()?;
    let window = hidden("Watch", Some(procedure))?;
    // SAFETY: the window belongs to this thread. Without this message only the
    // blinking of apps that ask for attention would be missing.
    let _ = unsafe { RegisterShellHookWindow(window) };
    if !minimizing_is_animated() {
        log::write("Windows doesn't animate minimizing now, so nothing goes into an icon");
    }
    WATCH.set(Some(Watch {
        window,
        notifier,
        order: Vec::new(),
        calling: Vec::new(),
        programs: HashMap::new(),
        sent: Vec::new(),
        sent_front: None,
        moving: false,
        above: (0, false),
        renamed: false,
        follow: None,
    }));
    for (first, last) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ] {
        if hook(first, last, 0).is_invalid() {
            return Err(format!("no events of the kind {first:#x}"));
        }
    }
    WATCHER.store(window.0 as isize, Ordering::Release);
    with_watch(|watch| {
        watch.look_at_front();
        watch.look_at_list();
    });
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing. Hook callbacks run in here.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn with_watch(action: impl FnOnce(&mut Watch)) {
    WATCH.with(|watch| {
        // Some calls below let Windows call us again. That event can be left
        // out, because the first look isn't finished yet.
        if let Ok(mut watch) = watch.try_borrow_mut()
            && let Some(watch) = watch.as_mut()
        {
            action(watch);
        }
    });
}

fn hook(first: u32, last: u32, thread: u32) -> HWINEVENTHOOK {
    let how = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    // SAFETY: the callback has the right signature. "Out of context" means that
    // it runs here, on this thread, and not inside the other program.
    unsafe { SetWinEventHook(first, last, None, Some(on_event), 0, thread, how) }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || window.is_invalid() {
        return;
    }
    with_watch(|watch| match event {
        EVENT_SYSTEM_FOREGROUND => {
            watch.look_at_front();
            watch.soon(TIMER_LIST, LIST_DELAY_MS);
        }
        EVENT_SYSTEM_MOVESIZESTART | EVENT_SYSTEM_MOVESIZEEND => {
            watch.moving = event == EVENT_SYSTEM_MOVESIZESTART;
            watch.look_at_front();
        }
        EVENT_OBJECT_LOCATIONCHANGE => {
            if watch.sent_front.is_some_and(|f| f.window == root_owner(window).0 as isize) {
                watch.soon(TIMER_FRONT, FRONT_DELAY_MS);
                watch.soon(TIMER_SETTLED, SETTLED_DELAY_MS);
            }
        }
        EVENT_OBJECT_NAMECHANGE => {
            // The first change starts the timer and later ones wait for it, or a
            // title that never rests would never be read.
            let is_front = watch.sent_front.is_some_and(|f| f.window == window.0 as isize);
            if is_front && !std::mem::replace(&mut watch.renamed, true) {
                watch.soon(TIMER_TITLE, TITLE_DELAY_MS);
            }
        }
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => {
            if watch.sent.iter().any(|w| w.handle == window.0 as isize) {
                watch.soon(TIMER_LIST, LIST_DELAY_MS);
            }
        }
        // SAFETY: works for any window, also for one that is gone.
        _ if unsafe { GetAncestor(window, GA_ROOT) } == window => {
            watch.soon(TIMER_LIST, LIST_DELAY_MS);
        }
        _ => {}
    });
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER => {
            // SAFETY: the timer belongs to this window.
            let _ = unsafe { KillTimer(Some(window), wparam.0) };
            with_watch(|watch| match wparam.0 {
                TIMER_FRONT | TIMER_SETTLED => watch.look_at_front(),
                TIMER_TITLE => watch.look_at_titles(),
                _ => {
                    watch.look_at_list();
                    watch.look_at_front();
                }
            });
        }
        WM_READ_AGAIN => with_watch(Watch::look_at_list),
        // Windows wants to know where the animation of minimizing ends.
        _ if wparam.0 as u32 == HSHELL_GETMINRECT && is_shell_message(message) => {
            let info = lparam.0 as *mut SHELLHOOKINFO;
            if info.is_null() {
                return LRESULT(0);
            }
            // SAFETY: with this message, Windows passes a structure of this kind
            // that is valid until the answer.
            let info = unsafe { &mut *info };
            let places = PLACES.lock().unwrap_or_else(|e| e.into_inner());
            let window = info.hwnd.0 as isize;
            let Some((_, r)) = places.iter().find(|(w, _)| *w == window) else {
                return LRESULT(0);
            };
            static FIRST: Once = Once::new();
            FIRST.call_once(|| log::write("windows are minimized into their icons"));
            info.rc = RECT { left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height };
            return LRESULT(1);
        }
        _ => {
            with_watch(|watch| {
                if !is_shell_message(message) {
                    return;
                }
                // A new title, which can have the number of new messages in it.
                if wparam.0 as u32 == HSHELL_REDRAW && !std::mem::replace(&mut watch.renamed, true)
                {
                    watch.soon(TIMER_TITLE, TITLE_DELAY_MS);
                }
                let flashes = wparam.0 as u32 == HSHELL_FLASH;
                if flashes && !watch.calling.contains(&lparam.0) {
                    watch.calling.push(lparam.0);
                    watch.soon(TIMER_LIST, LIST_DELAY_MS);
                }
            });
            // SAFETY: passes on exactly what Windows gave us.
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
    }
    LRESULT(0)
}

impl Watch {
    fn soon(&self, timer: usize, milliseconds: u32) {
        // SAFETY: the window belongs to this thread and there is no callback.
        unsafe { SetTimer(Some(self.window), timer, milliseconds, None) };
    }

    fn look_at_front(&mut self) {
        // SAFETY: takes no arguments. There may be no window in front.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return; // Between two windows. The next event tells more.
        }
        let mut front = describe_front(window);
        if self.sent_front.is_none_or(|sent| sent.window != front.window) {
            self.moving = false;
            self.order.retain(|w| *w != front.window);
            self.order.insert(0, front.window);
            self.calling.retain(|w| *w != front.window);
            self.follow_moves_of(window);
        }
        front.moving = self.moving;
        // Our own windows come in between, so this has a memory of its own.
        if self.above.0 != front.window {
            self.above = (front.window, process::is_out_of_reach(owner(front.window)));
        }
        front.above = self.above.1;
        // While Start has the keyboard, the app in front stays marked.
        if self.sent_front != Some(front) && !is_own(front.window) {
            // The list says where the maximized windows are.
            let full = |f: Front| f.maximized.then_some(f.rect);
            if self.sent_front.and_then(full) != full(front) {
                self.soon(TIMER_LIST, LIST_DELAY_MS);
            }
            self.sent_front = Some(front);
            self.notifier.send(Event::Front(front));
        }
    }

    /// Only for the thread of the window in front. Hearing about every movement
    /// in every program would keep the processor busy.
    fn follow_moves_of(&mut self, window: HWND) {
        // SAFETY: works for any window. The old hook was set on this thread.
        let thread = unsafe { GetWindowThreadProcessId(window, None) };
        if self.follow.is_some_and(|(followed, _)| followed == thread) {
            return;
        }
        if let Some((_, old)) = self.follow.take() {
            // SAFETY: as above.
            let _ = unsafe { UnhookWinEvent(old) };
        }
        if thread != 0 {
            // The two numbers follow each other.
            let new = hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, thread);
            self.follow = Some((thread, new));
        }
    }

    /// Only the titles, which is much quicker than the whole list.
    fn look_at_titles(&mut self) {
        self.renamed = false;
        let mut changed = false;
        for window in &mut self.sent {
            let new = title(HWND(window.handle as *mut _));
            if new != window.title && !new.is_empty() {
                window.title = new;
                changed = true;
            }
        }
        if changed {
            self.notifier.send(Event::Windows(self.sent.clone()));
        }
    }

    fn look_at_list(&mut self) {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: Windows calls `collect` only during this call, and passes back
        // the pointer to `handles`, which isn't used in any other way meanwhile.
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&raw mut handles as isize));
        }
        handles.retain(|w| belongs_on_the_bar(*w));
        // Known windows in the order of their use, then the others from top to
        // bottom, which is how Windows lists them.
        let rank = |w: &HWND| self.order.iter().position(|o| *o == w.0 as isize);
        handles.sort_by_key(|w| rank(w).unwrap_or(usize::MAX));
        self.order = handles.iter().map(|w| w.0 as isize).collect();
        self.calling.retain(|w| self.order.contains(w));

        let mut used = Vec::new();
        let list: Vec<WindowInfo> = handles
            .iter()
            .filter_map(|window| {
                let mut process = 0;
                // SAFETY: `process` is valid for writing.
                unsafe { GetWindowThreadProcessId(*window, Some(&mut process)) };
                used.push(process);
                let program = self.programs.entry(process).or_insert_with(|| program(process));
                if program.0.is_empty() {
                    return None;
                }
                let (app_id, relaunch) = own_words(*window);
                Some(WindowInfo {
                    handle: window.0 as isize,
                    title: title(*window),
                    app_id: app_id.or(program.1.clone()),
                    relaunch,
                    exe: program.0.clone(),
                    // SAFETY: works for any window.
                    minimized: unsafe { IsIconic(*window) }.as_bool(),
                    full: is_maximized(*window).then(|| outline(*window)),
                    calling: self.calling.contains(&(window.0 as isize)),
                })
            })
            .collect();
        // A number can belong to a new process later, so forget unused ones.
        self.programs.retain(|process, _| used.contains(process));
        if list != self.sent {
            self.sent.clone_from(&list);
            self.notifier.send(Event::Windows(list));
        }
    }
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the pointer that `look_at_list` passed in.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

/// The same rules as for the Windows taskbar: visible, not a tool, and not a
/// helper of another window.
fn belongs_on_the_bar(window: HWND) -> bool {
    let (mut cloaked, mut process) = (0u32, 0);
    // SAFETY: all calls work for any window, also for one that is gone. The
    // numbers are valid for writing, and their size is passed along.
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return false;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let has = |flag: u32| style & flag != 0;
        if !has(WS_EX_APPWINDOW.0) {
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            if owned || has(WS_EX_TOOLWINDOW.0) || has(WS_EX_NOACTIVATE.0) {
                return false;
            }
        }
        // Cloaked: on another desktop, or a Store app that is asleep.
        let size = size_of::<u32>() as u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
        GetWindowThreadProcessId(window, Some(&mut process));
        cloaked == 0
            && process != GetCurrentProcessId()
            && window != GetShellWindow()
            && !title(window).is_empty()
    }
}

fn title(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: the buffer is valid for writing. Unlike GetWindowText, this never
    // waits for the other program.
    unsafe { InternalGetWindowText(window, &mut buffer) };
    text(&buffer)
}

fn is_own(window: isize) -> bool {
    let mut process = 0;
    // SAFETY: `process` is valid for writing, and any window number may be asked.
    unsafe {
        GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut process));
        process == GetCurrentProcessId()
    }
}

fn root_owner(window: HWND) -> HWND {
    // SAFETY: works for any window.
    let root = unsafe { GetAncestor(window, GA_ROOTOWNER) };
    if root.is_invalid() { window } else { root }
}

fn outline(window: HWND) -> PixelRect {
    let mut r = RECT::default();
    // SAFETY: works for any window, and `r` is valid for writing.
    let _ = unsafe { GetWindowRect(window, &mut r) };
    PixelRect { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top }
}

/// Browsers in full screen stay "maximized" but lose their frame.
fn is_maximized(window: HWND) -> bool {
    // SAFETY: both work for any window.
    let (full, style) = unsafe { (IsZoomed(window), GetWindowLongPtrW(window, GWL_STYLE)) };
    full.as_bool() && style as u32 & (WS_CAPTION | WS_THICKFRAME).0 != 0
}

fn describe_front(window: HWND) -> Front {
    let r = outline(window);
    let mut class = [0u16; 64];
    // SAFETY: all calls work for any window, and the buffers are valid for writing.
    unsafe {
        GetClassNameW(window, &mut class);
        let class = text(&class);
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        let state = SHQueryUserNotificationState();
        Front {
            window: root_owner(window).0 as isize,
            rect: r,
            buttons: buttons(window, &r, style),
            can: Can {
                minimize: style & WS_MINIMIZEBOX.0 != 0,
                maximize: style & WS_MAXIMIZEBOX.0 != 0,
            },
            moving: false,
            above: false,
            maximized: is_maximized(window),
            desktop: window == GetShellWindow() || class == "WorkerW" || class == "Progman",
            exclusive: state.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN),
        }
    }
}

/// Where minimize, maximize and close are, in pixels of the desktop. Empty for a
/// window without them.
fn buttons(window: HWND, outside: &PixelRect, style: u32) -> PixelRect {
    if style & WS_CAPTION.0 != WS_CAPTION.0 || style & WS_SYSMENU.0 == 0 {
        return PixelRect::default();
    }
    let read = |attribute| {
        let mut r = RECT::default();
        let size = size_of::<RECT>() as u32;
        // SAFETY: works for any window. `r` is valid for writing and has the size
        // that is passed along.
        let known = unsafe { DwmGetWindowAttribute(window, attribute, (&raw mut r).cast(), size) };
        known.ok().filter(|()| r.right > r.left && r.bottom > r.top).map(|()| r)
    };
    if process::is_out_of_reach(owner(window.0 as isize)) {
        return PixelRect::default(); // A click on ours would do nothing.
    }
    // Without the invisible border for the pointer.
    let Some(frame) = read(DWMWA_EXTENDED_FRAME_BOUNDS) else { return PixelRect::default() };
    let dpi = monitor::dpi_of(window);
    // SAFETY: works for any window.
    let scaled_by_windows = unsafe { GetDpiForWindow(window) } != dpi;
    match read(DWMWA_CAPTION_BUTTON_BOUNDS) {
        // Windows counts from the corner of the window. If it enlarges the picture
        // of an old program, only the size is in real pixels.
        Some(r) => PixelRect {
            x: if scaled_by_windows {
                frame.right - (r.right - r.left)
            } else {
                outside.x + r.left
            },
            // A maximized window begins above the visible part.
            y: frame.top.max(outside.y + r.top),
            width: r.right - r.left,
            height: outside.y + r.bottom - frame.top.max(outside.y + r.top),
        },
        // Browsers and Store apps draw their own, nearly always in the usual place.
        None => {
            let count = if style & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 != 0 { 3.0 } else { 1.0 };
            let width = to_pixels(46.0 * count, dpi);
            PixelRect { x: frame.right - width, y: frame.top, width, height: to_pixels(34.0, dpi) }
        }
    }
}

/// The process that made this window, or 0 if the window is gone.
pub(crate) fn owner(window: isize) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is valid for writing. A window that is gone changes
    // nothing.
    unsafe { GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut process)) };
    process
}

/// The program's path, and the id of an app from the Store or another package.
/// Asks only for what Task Manager may see too.
pub(crate) fn program(process: u32) -> (String, Option<String>) {
    let mut path = [0u16; 1024];
    let mut id = [0u16; 512];
    let (mut path_length, mut id_length) = (path.len() as u32, id.len() as u32);
    // SAFETY: the buffers are valid for writing, and their lengths are passed
    // along. The handle is open during both calls.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
            return Default::default();
        };
        let handle = Handle::new(handle);
        let found = QueryFullProcessImageNameW(
            handle.raw(),
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut path_length,
        );
        let packaged =
            GetApplicationUserModelId(handle.raw(), &mut id_length, Some(PWSTR(id.as_mut_ptr())));
        let path = if found.is_ok() { text(&path) } else { String::new() };
        (path, packaged.is_ok().then(|| text(&id)))
    }
}

/// What the window says about its app: the id, and how to start it again.
fn own_words(window: HWND) -> (Option<String>, Option<Relaunch>) {
    // SAFETY: COM runs on this thread, and the call works for any window.
    let Ok(store) = (unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(window) }) else {
        return (None, None);
    };
    let Some(app_id) = text_in(&store, &PKEY_AppUserModel_ID) else { return (None, None) };
    // Windows wants the command and the name together, and only with an own id.
    let relaunch = || {
        Some(Relaunch {
            command: text_in(&store, &PKEY_AppUserModel_RelaunchCommand)?,
            name: resolved(text_in(&store, &PKEY_AppUserModel_RelaunchDisplayNameResource)?)?,
            icon: text_in(&store, &PKEY_AppUserModel_RelaunchIconResource),
        })
    };
    let relaunch = relaunch();
    (Some(app_id), relaunch)
}

fn text_in(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: the store is alive, and `take` frees the text.
    let text = unsafe {
        let value = store.GetValue(key).ok()?;
        if value.is_empty() {
            return None;
        }
        take(PropVariantToStringAlloc(&value).ok()?)?
    };
    (!text.is_empty()).then_some(text)
}

/// A name can be a place in a program's file, such as `@shell32.dll,-19263`.
fn resolved(name: String) -> Option<String> {
    if !name.starts_with('@') {
        return Some(name);
    }
    let mut found = [0u16; 256];
    // SAFETY: the name ends with a zero, and Windows gets the size of the buffer.
    unsafe { SHLoadIndirectString(PCWSTR(wide(&name).as_ptr()), &mut found, None) }.ok()?;
    let end = found.iter().position(|c| *c == 0)?;
    String::from_utf16(&found[..end]).ok().filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints how each window's app wants to be started again. Names can be the
    /// names of people, so it only prints their length.
    #[test]
    #[ignore = "looks at the windows that are open right now"]
    fn what_windows_say_about_their_apps() {
        let _com = Com::start().unwrap();
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: as in `look_at_list`.
        unsafe { EnumWindows(Some(collect), LPARAM(&raw mut handles as isize)) }.unwrap();
        handles.retain(|w| belongs_on_the_bar(*w));
        for window in handles {
            let started = std::time::Instant::now();
            let (id, relaunch) = own_words(window);
            let took = started.elapsed();
            let Some(r) = relaunch else {
                println!("{id:?} says nothing more, {took:?}");
                continue;
            };
            println!(
                "{id:?} {took:?}\n  {}\n  name of {} letters, icon {:?}",
                r.command,
                r.name.chars().count(),
                r.icon
            );
        }
    }

    /// Prints programs and ids, but no titles.
    #[test]
    #[ignore = "looks at the windows that are open right now"]
    fn every_open_app_has_an_icon() {
        let _com = Com::start().unwrap();
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: as in `look_at_list`.
        unsafe { EnumWindows(Some(collect), LPARAM(&raw mut handles as isize)) }.unwrap();
        handles.retain(|w| belongs_on_the_bar(*w));
        for window in handles {
            let mut process = 0;
            // SAFETY: `process` is valid for writing.
            unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
            let (exe, package) = program(process);
            let (own, relaunch) = own_words(window);
            let request = bar_core::state::Request::Load {
                app: 1,
                icon: relaunch.and_then(|r| r.icon),
                target: Some(exe.clone()),
                app_id: own.clone().or(package.clone()),
                window: window.0 as isize,
                size: 33,
            };
            let started = std::time::Instant::now();
            let Some(Event::Loaded { picture, name, .. }) = crate::work::look_up(request) else {
                panic!()
            };
            println!(
                "{exe}\n  own={own:?} package={package:?} name={name:?} {picture:?} {:?}",
                started.elapsed()
            );
            assert!(picture.is_some(), "{exe}");
        }
    }
}
