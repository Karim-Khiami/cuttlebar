//! The main thread's message loop and its hidden window.
//!
//! The hidden window receives what Windows announces to everybody, and the
//! timers. Window procedures only put events in a queue. The loop hands them to
//! the caller, which decides what happens.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use bar_core::app::window_class;
pub use bar_core::state::Event;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    IDC_ARROW, KillTimer, LoadCursorW, MSG, PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC,
    PostMessageW, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_DOWN, RegisterClassExW, RegisterWindowMessageW, SPI_SETWORKAREA,
    SetTimer, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_INPUT,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER, WNDCLASSEXW,
    WNDPROC, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WindowFromPoint,
};
use windows::core::{PCWSTR, w};

use crate::{Result, clipboard, look, overlay, system, wide};

/// Something is waiting in `INBOX`.
const WM_NOTICE: u32 = WM_APP + 1;
const TIMER_SECOND: usize = 1;
const TIMER_BEAT: usize = 2;
const TIMER_MINUTE: usize = 3;
const TIMER_WAIT: usize = 4;
/// About the time that an icon needs to come down again.
const BEAT_MS: u32 = 640;

type Inbox = Arc<Mutex<VecDeque<Event>>>;

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
    /// What other threads have sent.
    static INBOX: Inbox = Inbox::default();
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Windows may end the process as soon as the message about sign-out is
    /// answered, so that one can't wait in the queue.
    static ON_SESSION_END: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

pub(crate) fn push(event: Event) {
    QUEUE.with_borrow_mut(|queue| match (queue.back_mut(), &event) {
        // Only the last place of the pointer counts.
        (Some(last @ Event::Moved { .. }), Event::Moved { .. }) => *last = event,
        (Some(last), _) if *last == event && is_a_question(&event) => {}
        _ => queue.push_back(event),
    });
}

/// Asking twice in a row gives the same answer.
fn is_a_question(event: &Event) -> bool {
    matches!(event, Event::DisplayChanged | Event::LookChanged)
}

/// Lets any thread send events to the main one.
#[derive(Clone)]
pub struct Notifier {
    window: isize,
    inbox: Inbox,
}

impl Notifier {
    /// For a test without a main loop.
    #[cfg(test)]
    pub(crate) fn nobody() -> Self {
        Self { window: 0, inbox: Inbox::default() }
    }

    pub fn send(&self, event: Event) {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner).push_back(event);
        // SAFETY: posting to a window from any thread is allowed. If the window
        // is gone, the call fails and nothing happens.
        let _ = unsafe {
            PostMessageW(Some(HWND(self.window as *mut _)), WM_NOTICE, WPARAM(0), LPARAM(0))
        };
    }
}

/// A window class of this app. Registering the same one again changes nothing.
pub(crate) fn class(kind: &str, procedure: WNDPROC) -> Result<Vec<u16>> {
    let name = wide(&window_class(kind));
    // SAFETY: the name ends with a zero and lives through the calls, and window
    // procedures stay valid for the whole life of the process.
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| format!("own module: {e}"))?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: procedure,
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&class);
    }
    Ok(name)
}

/// A window that is never shown. It is a normal top-level window, because
/// message-only windows don't receive broadcasts like `TaskbarCreated`.
pub(crate) fn hidden(kind: &str, procedure: WNDPROC) -> Result<HWND> {
    let name = class(kind, procedure)?;
    let style: WINDOW_EX_STYLE = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    // SAFETY: the class exists, and the name lives through the call.
    unsafe {
        CreateWindowExW(
            style,
            PCWSTR(name.as_ptr()),
            PCWSTR(name.as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| format!("window {kind}: {e}"))
}

pub struct Window(HWND);

impl Window {
    pub fn create() -> Result<Self> {
        // SAFETY: the text is a constant.
        TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        let window = Self(hidden("Main", Some(procedure))?);
        window.wait_for_next_minute();
        Ok(window)
    }

    pub fn notifier(&self) -> Notifier {
        Notifier { window: self.0.0 as isize, inbox: INBOX.with(Arc::clone) }
    }

    /// For calls that need a window of this thread.
    pub fn handle(&self) -> HWND {
        self.0
    }

    pub fn copy(&self, text: &str) -> Result<()> {
        clipboard::put_text(self.0, text)
    }

    /// Sends `Event::Second` every second, or stops that.
    pub fn tick(&self, on: bool) {
        self.timer(TIMER_SECOND, on.then_some(1000));
    }

    /// Sends `Event::Beat` for as long as icons hop, or stops that.
    pub fn beat(&self, on: bool) {
        self.timer(TIMER_BEAT, on.then_some(BEAT_MS));
    }

    fn wait_for_next_minute(&self) {
        wait_for_next_minute(self.0);
    }

    /// Sends `Event::Waited` once, or not any more.
    pub fn wait(&self, milliseconds: Option<u32>) {
        self.timer(TIMER_WAIT, milliseconds);
    }

    fn timer(&self, id: usize, milliseconds: Option<u32>) {
        // SAFETY: the window belongs to this thread and there is no callback.
        unsafe {
            match milliseconds {
                Some(time) => {
                    SetTimer(Some(self.0), id, time, None);
                }
                None => {
                    let _ = KillTimer(Some(self.0), id);
                }
            }
        }
    }

    /// Sends `Event::PressedElsewhere` for clicks outside the bar. This is Raw
    /// Input, not a hook: Windows sends us a copy, and nothing waits for us.
    pub fn watch_clicks(&self, on: bool) -> Result<()> {
        let device = RAWINPUTDEVICE {
            usUsagePage: 1, // Generic desktop controls.
            usUsage: 2,     // Mouse.
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            // Removing asks for an empty target.
            hwndTarget: if on { self.0 } else { HWND::default() },
        };
        // SAFETY: the window belongs to this thread, and the size is right.
        unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
            .map_err(|e| format!("watching for clicks elsewhere: {e}"))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// One timer per minute keeps the clock right and lets the processor sleep.
fn wait_for_next_minute(window: HWND) {
    // SAFETY: reads the clock, and sets a timer of a window of this thread.
    unsafe {
        let now = GetLocalTime();
        let passed = u32::from(now.wSecond) * 1000 + u32::from(now.wMilliseconds);
        // A bit late is better than a bit early, which would show the old minute.
        SetTimer(Some(window), TIMER_MINUTE, 60_020 - passed.min(59_999), None);
    }
}

/// What to do when the user signs out or shuts down. It has a few seconds.
pub fn on_session_end(action: impl FnOnce() + 'static) {
    ON_SESSION_END.set(Some(Box::new(action)));
}

/// Runs until `handle` returns `false`. The thread sleeps in `GetMessageW`
/// whenever there is nothing to do.
pub fn run(mut handle: impl FnMut(Event) -> bool) {
    let mut message = MSG::default();
    loop {
        while let Some(event) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
            if !handle(event) {
                return;
            }
        }
        // SAFETY: `message` is valid for writing. -1 means an error, 0 means quit.
        unsafe {
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                return;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NOTICE => INBOX.with(|inbox| {
            let waiting =
                std::mem::take(&mut *inbox.lock().unwrap_or_else(PoisonError::into_inner));
            waiting.into_iter().for_each(push);
        }),
        WM_TIMER => match wparam.0 {
            TIMER_SECOND => push(Event::Second),
            TIMER_BEAT => push(Event::Beat),
            TIMER_WAIT => {
                // SAFETY: the timer belongs to this window.
                let _ = unsafe { KillTimer(Some(window), TIMER_WAIT) };
                push(Event::Waited);
            }
            _ => clock_changed(window),
        },
        WM_TIMECHANGE => clock_changed(window),
        WM_POWERBROADCAST => {
            match wparam.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => clock_changed(window),
                PBT_APMPOWERSTATUSCHANGE => push(Event::Fact(system::battery())),
                _ => {}
            }
            return LRESULT(1);
        }
        WM_DISPLAYCHANGE => push(Event::DisplayChanged),
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => push(Event::DisplayChanged),
        WM_SETTINGCHANGE => {
            push(Event::LookChanged);
            // The user may have chosen another way to write the time.
            push(Event::Clock(look::clock()));
        }
        WM_INPUT => {
            if is_click_elsewhere(lparam) {
                push(Event::PressedElsewhere);
            }
            // SAFETY: passes on exactly what Windows gave us. It frees the input.
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0
                && let Some(action) = ON_SESSION_END.take()
            {
                action();
            }
        }
        created if created != 0 && created == TASKBAR_CREATED.get() => push(Event::TaskbarCreated),
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn clock_changed(window: HWND) {
    push(Event::Clock(look::clock()));
    push(Event::Fact(system::battery()));
    wait_for_next_minute(window);
}

fn is_click_elsewhere(input: LPARAM) -> bool {
    const DOWN: u32 =
        RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN;
    let mut data = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let mut place = POINT::default();
    // SAFETY: `data` has room for `size` bytes, which is enough for mouse input.
    // The mouse part is only read when Windows says that this is a mouse.
    unsafe {
        let read = GetRawInputData(
            HRAWINPUT(input.0 as *mut _),
            RID_INPUT,
            Some((&raw mut data).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if read == u32::MAX || data.header.dwType != RIM_TYPEMOUSE.0 {
            return false;
        }
        let buttons = u32::from(data.data.mouse.Anonymous.Anonymous.usButtonFlags);
        buttons & DOWN != 0
            && GetCursorPos(&mut place).is_ok()
            && !overlay::is_ours(WindowFromPoint(place))
    }
}
