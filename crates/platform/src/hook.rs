//! The keyboard hook, on a thread of its own. Full mode only.
//!
//! Windows waits for this code at every key press on the whole PC, and removes
//! a hook that is slow. So it only runs `bar_core::keyboard` and sends events.
//! Everything else happens on other threads.

use std::cell::RefCell;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::Instant;

use bar_core::keyboard::{self, Keyboard, Taken, Verdict, code};
use bar_core::state::Event;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, ToUnicodeEx, VIRTUAL_KEY, VK_CAPITAL, VK_LBUTTON, VK_RBUTTON,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_QUIT,
};

use crate::loan::Loan;
use crate::window::Notifier;
use crate::{Result, log};

const MASK: u32 = WM_APP + 1;
const READY: u32 = WM_APP + 2;
const CLOSED: u32 = WM_APP + 3;
const RENEW: u32 = WM_APP + 4;
const ABOVE: u32 = WM_APP + 5;

/// Marks our own key presses, so that the hook lets them pass.
const OURS: usize = 0x5469_6465;

struct Inside {
    keyboard: Keyboard,
    notifier: Notifier,
    started: Instant,
    thread: u32,
    /// When the hook heard Win go down, on Windows' clock.
    win_heard: Option<u32>,
}

thread_local! {
    static INSIDE: RefCell<Option<Inside>> = const { RefCell::new(None) };
    /// Apart from the rest, because moving the focus can call the hook again.
    static LOAN: RefCell<Option<Loan>> = const { RefCell::new(None) };
}

/// The hook exists as long as this value.
pub struct Hook {
    thread: u32,
    handle: Option<JoinHandle<()>>,
}

impl Hook {
    /// `None` if the settings give every key back to Windows.
    pub fn start(taken: Taken, notifier: Notifier) -> Result<Option<Self>> {
        if !taken.any() {
            return Ok(None);
        }
        let (sender, answer) = channel();
        let handle = std::thread::spawn(move || {
            // SAFETY: only asks for a number.
            let thread = unsafe { GetCurrentThreadId() };
            let keyboard = Keyboard::new(taken);
            let inside =
                Inside { keyboard, notifier, started: Instant::now(), thread, win_heard: None };
            INSIDE.set(Some(inside));
            if taken.win {
                match Loan::create() {
                    Ok(loan) => LOAN.set(Some(loan)),
                    Err(why) => log::write(&why),
                }
            }
            match install() {
                Ok(hook) => {
                    let _ = sender.send(Ok(thread));
                    run(hook);
                }
                Err(why) => {
                    let _ = sender.send(Err(why));
                }
            }
            LOAN.set(None);
        });
        let thread = answer.recv().map_err(|_| "the keyboard thread ended")??;
        Ok(Some(Self { thread, handle: Some(handle) }))
    }

    fn tell(&self, message: u32) {
        self.tell_with(message, 0);
    }

    fn tell_with(&self, message: u32, number: usize) {
        // SAFETY: plain numbers. If the thread is gone, nothing happens.
        let _ = unsafe { PostThreadMessageW(self.thread, message, WPARAM(number), LPARAM(0)) };
    }

    /// Does the window in front belong to a program with administrator rights?
    /// The hook is deaf then, and a hotkey tells about Win.
    pub fn above(&self, above: bool) {
        self.tell_with(ABOVE, above.into());
    }

    /// Start has the focus, so letters don't have to be caught any more.
    pub fn start_is_ready(&self) {
        self.tell(READY);
    }

    pub fn list_is_closed(&self) {
        self.tell(CLOSED);
    }

    /// Windows can remove a hook without telling anybody. There is no way to
    /// find out, so it is installed again from time to time.
    pub fn renew(&self) {
        self.tell(RENEW);
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        self.tell(WM_QUIT);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn install() -> Result<HHOOK> {
    // SAFETY: the procedure lives in this program, which stays loaded.
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| format!("own module: {e}"))?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(procedure), Some(module.into()), 0)
            .map_err(|e| format!("the keyboard hook: {e}"))
    }
}

fn run(mut hook: HHOOK) {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing. The hook was installed by this
    // thread and is removed exactly once.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match message.message {
                MASK => tap(VIRTUAL_KEY(code::NOTHING as u16)),
                READY => with_inside(|i| i.keyboard.start_is_ready()),
                CLOSED => with_inside(|i| i.keyboard.list_is_closed()),
                RENEW => match install() {
                    Ok(new) => {
                        let _ = UnhookWindowsHookEx(std::mem::replace(&mut hook, new));
                    }
                    Err(why) => log::write(&why),
                },
                ABOVE => with_loan(|loan| loan.listen(message.wParam.0 != 0)),
                // The upper half of the number is the key.
                WM_HOTKEY => hotkey((message.lParam.0 as usize >> 16) as u32, message.time),
                _ => {
                    DispatchMessageW(&message);
                }
            }
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

fn with_inside(action: impl FnOnce(&mut Inside)) {
    INSIDE.with_borrow_mut(|inside| {
        if let Some(inside) = inside {
            action(inside);
        }
    });
}

fn with_loan(action: impl FnOnce(&Loan)) {
    LOAN.with_borrow(|loan| {
        if let Some(loan) = loan {
            action(loan);
        }
    });
}

/// Win went down as a hotkey. If the hook heard it too, there is nothing to do.
///
/// The list of pressed keys can't answer that: if an earlier press of Win went
/// up unheard, it is still in there.
fn hotkey(win: u32, time: u32) {
    /// Windows asks the hook first and sends the hotkey right after.
    const SAME_PRESS: u32 = 100;
    let mut heard = None;
    with_inside(|inside| heard = inside.win_heard);
    if heard.is_some_and(|heard| time.wrapping_sub(heard) < SAME_PRESS) {
        return;
    }
    with_loan(|loan| {
        if loan.take(win) {
            with_inside(|inside| inside.keyboard.borrowed(win));
            // Without this, Windows would open its own Start on release.
            tap(VIRTUAL_KEY(code::NOTHING as u16));
        }
    });
}

fn is_down(key: u32) -> bool {
    // SAFETY: only reads the state of a key.
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

/// Presses and releases a key that no program uses.
pub(crate) fn tap(key: VIRTUAL_KEY) {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: key, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() },
        },
    };
    let both = [input(Default::default()), input(KEYEVENTF_KEYUP)];
    // SAFETY: the list is valid, and the size is the one of its elements.
    unsafe { SendInput(&both, size_of::<INPUT>() as i32) };
}

unsafe extern "system" fn procedure(hook_code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if hook_code == HC_ACTION as i32 {
        // SAFETY: with HC_ACTION, Windows passes this structure, and it lives
        // through the call.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != OURS && swallow(key) {
            return LRESULT(1);
        }
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { CallNextHookEx(None, hook_code, wparam, lparam) }
}

fn swallow(key: &KBDLLHOOKSTRUCT) -> bool {
    let mut swallowed = false;
    let mut focus = keyboard::Loan::Keep;
    with_inside(|inside| {
        let now = inside.started.elapsed().as_millis() as u64;
        let was_switching = inside.keyboard.is_switching();
        let verdict = if key.flags.contains(LLKHF_UP) {
            if is_down(VK_LBUTTON.0.into()) || is_down(VK_RBUTTON.0.into()) {
                inside.keyboard.mouse();
            }
            inside.keyboard.release(key.vkCode, now)
        } else {
            if matches!(key.vkCode, code::LEFT_WIN | code::RIGHT_WIN) {
                inside.win_heard = Some(key.time);
            }
            inside.keyboard.forget_released(is_down);
            inside.keyboard.press(key.vkCode, now)
        };
        let Verdict { swallow, mask, letters, event, loan } = verdict;
        focus = loan;
        if mask {
            // Later, from the message loop: nothing may slow down this call.
            // SAFETY: a message to this thread itself, with plain numbers.
            let _ = unsafe { PostThreadMessageW(inside.thread, MASK, WPARAM(0), LPARAM(0)) };
        }
        if letters && let Some(text) = letters_of(key, inside.keyboard.shift()) {
            let list = was_switching;
            let event = if list { Event::ListTyped(text) } else { Event::Typed(text) };
            inside.notifier.send(event);
        }
        if let Some(event) = event {
            inside.notifier.send(event);
        }
        swallowed = swallow;
    });
    match focus {
        keyboard::Loan::Keep => {}
        // Now, because Windows gives the key to the program in front.
        keyboard::Loan::Return => with_loan(Loan::give_back),
        keyboard::Loan::PassOn => with_loan(Loan::pass_on),
    }
    swallowed
}

/// What this key types with the keyboard layout of the window in front.
fn letters_of(key: &KBDLLHOOKSTRUCT, shift: bool) -> Option<String> {
    /// Leaves accents that wait for their letter as they are.
    const DONT_TOUCH: u32 = 4;
    let mut state = [0u8; 256];
    state[usize::from(VK_SHIFT.0)] = if shift { 0x80 } else { 0 };
    let mut units = [0u16; 8];
    // SAFETY: only reads, and the buffers are valid through the calls.
    let count = unsafe {
        state[usize::from(VK_CAPITAL.0)] = GetKeyState(VK_CAPITAL.0.into()) as u8 & 1;
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        ToUnicodeEx(key.vkCode, key.scanCode, &state, &mut units, DONT_TOUCH, Some(layout))
    };
    let text = String::from_utf16_lossy(units.get(..usize::try_from(count).ok()?)?);
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}
