//! Explorer's taskbar: read, hide, show.
//!
//! Explorer has to answer most of these calls and can hang, so callers run them
//! through `with_timeout`.

use std::cell::Cell;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use bar_core::taskbar::{RestorePlan, TaskbarState};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_SHOW, FindWindowExW, GetShellWindow, GetSystemMetrics, GetWindowThreadProcessId,
    IsWindowVisible, OBJID_WINDOW, SHOW_WINDOW_CMD, SM_SHUTTINGDOWN, SW_HIDE, SW_SHOWNA,
    ShowWindowAsync, WINEVENT_OUTOFCONTEXT,
};
use windows::core::{PCWSTR, w};

use crate::process::{self, Job};
use crate::window::{self, Event};
use crate::{Result, log};

const MAIN_CLASS: PCWSTR = w!("Shell_TrayWnd");
const SECOND_CLASS: PCWSTR = w!("Shell_SecondaryTrayWnd");
/// So much time Windows gets to start Explorer by itself.
const EXPLORER_DELAY: Duration = Duration::from_secs(3);

/// Runs a call on its own thread and gives up waiting after `limit`. The thread
/// itself can't be stopped, so a hanging one is left behind.
pub fn with_timeout<T: Send + 'static>(
    limit: Duration,
    call: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(call()));
    receiver.recv_timeout(limit).map_err(|_| String::from("Explorer does not answer"))?
}

fn windows_of(class: PCWSTR) -> Vec<HWND> {
    let mut found = Vec::new();
    let mut after = None;
    // SAFETY: the class name is a constant that ends with a zero. A window that
    // closes in the meantime only ends the loop early.
    while let Ok(next) = unsafe { FindWindowExW(None, after, class, PCWSTR::null()) } {
        found.push(next);
        after = Some(next);
        if found.len() >= 32 {
            break; // More taskbars than monitors would mean we are going in circles.
        }
    }
    found
}

/// The main taskbar first, then the ones on other monitors.
fn all_windows() -> Vec<HWND> {
    let mut windows = windows_of(MAIN_CLASS);
    windows.extend(windows_of(SECOND_CLASS));
    windows
}

fn is_visible(window: HWND) -> bool {
    // SAFETY: works for any value, also for a window that is gone.
    unsafe { IsWindowVisible(window) }.as_bool()
}

fn auto_hide(main: HWND) -> bool {
    let mut data =
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: main, ..Default::default() };
    // SAFETY: `data` is valid and has its size filled in.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    state as u32 & ABS_AUTOHIDE != 0
}

fn set_auto_hide(main: HWND, on: bool) {
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: main,
        lParam: LPARAM(if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as isize),
        ..Default::default()
    };
    // SAFETY: `data` is valid and has its size filled in. The result is always TRUE.
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

fn show_all(windows: &[HWND], command: SHOW_WINDOW_CMD) {
    for window in windows {
        // SAFETY: only posts a request to the thread that owns the window.
        let _ = unsafe { ShowWindowAsync(*window, command) };
    }
}

pub fn read() -> Result<TaskbarState> {
    let windows = all_windows();
    let main = *windows.first().ok_or("Explorer has no taskbar right now")?;
    Ok(TaskbarState { visible: windows.iter().all(|w| is_visible(*w)), auto_hide: auto_hide(main) })
}

/// Waits until `done` is true for the current state, or the time is over.
fn settle(limit: Duration, done: impl Fn(TaskbarState) -> bool) -> Result<bool> {
    let end = Instant::now() + limit;
    loop {
        if done(read()?) {
            return Ok(true);
        }
        if Instant::now() > end {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Hides the taskbar on every monitor. Only full mode may call this.
pub fn hide() -> Result<()> {
    let windows = all_windows();
    let main = *windows.first().ok_or("Explorer has no taskbar right now")?;
    set_auto_hide(main, true); // Gives up the reserved space.
    show_all(&windows, SW_HIDE);
    match settle(Duration::from_secs(2), |s| !s.visible)? {
        true => Ok(()),
        false => Err("the taskbar stayed visible".into()),
    }
}

/// The same for a new Explorer, without waiting for the result. The watch sees
/// it if the taskbar appears once more.
pub fn hide_again() -> Result<()> {
    let windows = all_windows();
    let main = *windows.first().ok_or("Explorer has no taskbar right now")?;
    if !auto_hide(main) {
        set_auto_hide(main, true);
    }
    show_all(&windows, SW_HIDE);
    Ok(())
}

/// Windows normally starts Explorer again by itself, but not always. Without it
/// there is no taskbar to restore, and the screen stays black.
fn start_explorer_if_missing() {
    // SAFETY: both only return a value.
    let (desktop, leaving) = unsafe { (GetShellWindow(), GetSystemMetrics(SM_SHUTTINGDOWN)) };
    if !desktop.is_invalid() || leaving != 0 {
        return;
    }
    log::write("Explorer is gone, so it is started again");
    let folder = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let program = Path::new(&folder).join("explorer.exe");
    if let Err(why) = process::start::<&str>(&program, &[], Job::Leave) {
        log::write(&why);
    }
}

/// Follows the plan and checks the result. Waits for Explorer if it is just
/// starting, and starts it if it doesn't come by itself.
pub fn restore(plan: RestorePlan) -> Result<()> {
    if plan == RestorePlan::NOTHING {
        return Ok(());
    }
    let end = Instant::now() + Duration::from_secs(30);
    let mut help_at = Some(Instant::now() + EXPLORER_DELAY);
    let mut last = String::new();
    while Instant::now() < end {
        let windows = all_windows();
        if let Some(main) = windows.first() {
            if let Some(on) = plan.auto_hide {
                set_auto_hide(*main, on);
            }
            if plan.show {
                show_all(&windows, SW_SHOWNA);
            }
            let good = |s: TaskbarState| {
                (s.visible || !plan.show) && plan.auto_hide.is_none_or(|on| s.auto_hide == on)
            };
            match settle(Duration::from_secs(1), good) {
                Ok(true) => return Ok(()),
                Ok(false) => last = "Explorer did not follow".into(),
                Err(why) => last = why,
            }
        } else {
            last = "Explorer is not running".into();
            if help_at.is_some_and(|at| Instant::now() > at) {
                help_at = None; // Once is enough.
                start_explorer_if_missing();
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(format!("the taskbar could not be restored: {last}"))
}

/// Hides a taskbar window at once when Explorer shows it again, and reports it.
///
/// That is normal: after auto-hide was switched on, the animation of Explorer
/// shows the taskbar three or four times within half a second.
pub struct Watch(HWINEVENTHOOK);

thread_local! {
    /// The current watch lives on the main thread, like its callback.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static SHOWN: Cell<u32> = const { Cell::new(0) };
}

impl Watch {
    /// Must be called on the main thread, which runs the message loop.
    pub fn start() -> Result<Self> {
        let main = *all_windows().first().ok_or("Explorer has no taskbar right now")?;
        let mut explorer = 0;
        // SAFETY: `explorer` is valid for writing. The callback has the right
        // signature and is called on this thread, outside of Explorer.
        let hook = unsafe {
            GetWindowThreadProcessId(main, Some(&mut explorer));
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(on_show),
                explorer,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            return Err("watching the taskbar failed".into());
        }
        WATCHING.set(true);
        Ok(Self(hook))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        WATCHING.set(false);
        let times = SHOWN.replace(0);
        if times > 0 {
            log::write(&format!("Explorer showed the taskbar {times} times, it was hidden again"));
        }
        // SAFETY: the hook was set on this thread and is removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn on_show(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && WATCHING.get() && all_windows().contains(&window) {
        show_all(&[window], SW_HIDE);
        SHOWN.set(SHOWN.get() + 1);
        window::push(Event::TaskbarShown);
    }
}
