//! What the keyboard hook does with each key. The hook calls Windows, and this
//! only decides, so every rule can be tested.
//!
//! The one rule above all others: if a key's press reached Windows, its release
//! must reach Windows too. Otherwise the key would stay down for every program.

use crate::state::Event;

/// Codes that Windows gives the keys.
pub mod code {
    pub const TAB: u32 = 0x09;
    pub const ENTER: u32 = 0x0D;
    pub const ESCAPE: u32 = 0x1B;
    pub const BACKSPACE: u32 = 0x08;
    pub const DELETE: u32 = 0x2E;
    pub const LEFT: u32 = 0x25;
    pub const UP: u32 = 0x26;
    pub const RIGHT: u32 = 0x27;
    pub const DOWN: u32 = 0x28;
    pub const HOME: u32 = 0x24;
    pub const END: u32 = 0x23;
    pub const PAGE_UP: u32 = 0x21;
    pub const PAGE_DOWN: u32 = 0x22;
    pub const A: u32 = 0x41;
    pub const C: u32 = 0x43;
    pub const V: u32 = 0x56;
    pub const X: u32 = 0x58;
    pub const ZERO: u32 = 0x30;
    pub const NINE: u32 = 0x39;
    pub const F4: u32 = 0x73;
    pub const LEFT_WIN: u32 = 0x5B;
    pub const RIGHT_WIN: u32 = 0x5C;
    pub const MENU: u32 = 0x5D;
    pub const LEFT_SHIFT: u32 = 0xA0;
    pub const RIGHT_SHIFT: u32 = 0xA1;
    pub const LEFT_CTRL: u32 = 0xA2;
    pub const RIGHT_CTRL: u32 = 0xA3;
    pub const LEFT_ALT: u32 = 0xA4;
    pub const RIGHT_ALT: u32 = 0xA5;
    /// Belongs to no key. Windows sees that Win or Alt wasn't pressed alone.
    pub const NOTHING: u32 = 0xE8;
}
use code::*;

/// A key that does something in an open panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    /// Enter with Ctrl and Shift: as administrator, like in Windows.
    AdminEnter,
    /// The key that opens a menu, next to the right Ctrl.
    Menu,
    Escape,
    Tab,
    BackTab,
    /// `true` with Ctrl: the whole word.
    Backspace(bool),
    Delete,
    /// An arrow, Home or End with Ctrl or Shift. `true` with Shift: selects.
    Caret(Go, bool),
    SelectAll,
    Copy,
    Cut,
}

/// Where the caret goes in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Go {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    /// The ends of the line.
    Home,
    End,
    /// The ends of the whole text.
    Top,
    Bottom,
}

impl Key {
    pub fn from_code(code: u32, shift: bool, ctrl: bool) -> Option<Self> {
        Some(match code {
            UP if shift => Self::Caret(Go::Up, true),
            DOWN if shift => Self::Caret(Go::Down, true),
            LEFT if ctrl => Self::Caret(Go::WordLeft, shift),
            RIGHT if ctrl => Self::Caret(Go::WordRight, shift),
            HOME if ctrl => Self::Caret(Go::Top, shift),
            END if ctrl => Self::Caret(Go::Bottom, shift),
            LEFT if shift => Self::Caret(Go::Left, true),
            RIGHT if shift => Self::Caret(Go::Right, true),
            HOME if shift => Self::Caret(Go::Home, true),
            END if shift => Self::Caret(Go::End, true),
            A if ctrl => Self::SelectAll,
            C if ctrl => Self::Copy,
            X if ctrl => Self::Cut,
            UP => Self::Up,
            DOWN => Self::Down,
            LEFT => Self::Left,
            RIGHT => Self::Right,
            HOME => Self::Home,
            END => Self::End,
            PAGE_UP => Self::PageUp,
            PAGE_DOWN => Self::PageDown,
            ENTER if ctrl && shift => Self::AdminEnter,
            ENTER => Self::Enter,
            MENU => Self::Menu,
            ESCAPE => Self::Escape,
            TAB if shift => Self::BackTab,
            TAB => Self::Tab,
            BACKSPACE => Self::Backspace(ctrl),
            DELETE => Self::Delete,
            _ => return None,
        })
    }

    /// The same key without Ctrl and Shift, for a list without any text.
    pub fn plain(self) -> Self {
        match self {
            Self::Caret(Go::Up, _) => Self::Up,
            Self::Caret(Go::Down, _) => Self::Down,
            Self::Caret(Go::Left | Go::WordLeft, _) => Self::Left,
            Self::Caret(Go::Right | Go::WordRight, _) => Self::Right,
            Self::Caret(Go::Home | Go::Top, _) => Self::Home,
            Self::Caret(Go::End | Go::Bottom, _) => Self::End,
            key => key,
        }
    }
}

/// The keys that Cuttlebar takes over. Each one is a switch in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Taken {
    /// A tap on the Windows key opens Start.
    pub win: bool,
    /// Alt+Tab shows Cuttlebar's window list.
    pub alt_tab: bool,
    /// Win+Tab shows all windows at once.
    pub win_tab: bool,
    /// Win+V shows what was copied.
    pub clips: bool,
    /// Win+1 to Win+0 open the apps on the bar.
    pub numbers: bool,
}

impl Taken {
    /// Without any, there is no hook at all.
    pub fn any(self) -> bool {
        self.win || self.alt_tab || self.win_tab || self.clips || self.numbers
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verdict {
    /// Windows and the other programs never hear about this key.
    pub swallow: bool,
    /// Send `NOTHING` once, so that Win or Alt doesn't count as pressed alone.
    pub mask: bool,
    /// Ask Windows which letters this key types, and send them as an event.
    pub letters: bool,
    pub event: Option<Event>,
    /// What happens to the focus that was borrowed for Win.
    pub loan: Loan,
}

/// Windows hides the keys of a program with administrator rights from the hook.
/// So Cuttlebar borrows the focus from such a program while Win is down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Loan {
    /// Nothing changes.
    #[default]
    Keep,
    /// The program gets the focus back before Windows hears about this key.
    Return,
    /// Cuttlebar opens something, which takes the focus over. If nothing does, the
    /// program gets it back a moment later.
    PassOn,
}

const PASS: Verdict =
    Verdict { swallow: false, mask: false, letters: false, event: None, loan: Loan::Keep };
const SWALLOW: Verdict = Verdict { swallow: true, ..PASS };

/// How long after a tap on Win the typed letters go to Start, in milliseconds,
/// if Start doesn't say that it has the focus.
const PATIENCE: u64 = 400;

#[derive(Debug, Default)]
pub struct Keyboard {
    taken: Taken,
    /// Pressed keys that Windows doesn't know about.
    hidden: Vec<u32>,
    /// Win is down, and nothing else happened since.
    win_alone: bool,
    down: Vec<u32>,
    /// The window list is open, and all keys go to it.
    switching: bool,
    /// Until then, keys belong to the Start that is about to open.
    opening: Option<u64>,
    /// The focus is borrowed from a program with administrator rights.
    borrowed: bool,
}

impl Keyboard {
    pub fn new(taken: Taken) -> Self {
        Self { taken, ..Default::default() }
    }

    /// Start has the focus now, or will not get it.
    pub fn start_is_ready(&mut self) {
        self.opening = None;
    }

    /// The window list has closed without the keyboard, for example by a click.
    pub fn list_is_closed(&mut self) {
        self.switching = false;
    }

    /// A mouse button counts as "something else" while Win is down.
    pub fn mouse(&mut self) {
        self.win_alone = false;
    }

    pub fn is_switching(&self) -> bool {
        self.switching
    }

    /// Only a hotkey told that Win went down, and the focus is borrowed since
    /// then. From here on the hook hears everything.
    pub fn borrowed(&mut self, win: u32) {
        self.down = vec![win];
        self.win_alone = self.taken.win && !self.switching;
        self.opening = None;
        self.borrowed = true;
    }

    /// Some keys go up without the hook hearing it: on the lock screen, or when
    /// their shortcut opened a program with administrator rights, like
    /// Ctrl+Shift+Esc does. `is_down` asks Windows, which doesn't know about the
    /// hidden ones.
    pub fn forget_released(&mut self, is_down: impl Fn(u32) -> bool) {
        let hidden = &self.hidden;
        self.down.retain(|c| hidden.contains(c) || is_down(*c));
    }

    fn is_down(&self, codes: [u32; 2]) -> bool {
        self.down.iter().any(|c| codes.contains(c))
    }

    pub fn shift(&self) -> bool {
        self.is_down([LEFT_SHIFT, RIGHT_SHIFT])
    }

    fn ctrl(&self) -> bool {
        self.is_down([LEFT_CTRL, RIGHT_CTRL])
    }

    /// `now` counts milliseconds from any fixed moment.
    pub fn press(&mut self, key: u32, now: u64) -> Verdict {
        let repeats = self.down.contains(&key);
        if !repeats {
            self.down.push(key);
        }
        let mut verdict = self.decide(key, repeats, now);
        // Shift and the others may still become a part of Cuttlebar's own keys.
        if self.borrowed && !repeats && !is_modifier(key) {
            self.borrowed = false;
            verdict.loan = if verdict.swallow { Loan::PassOn } else { Loan::Return };
        }
        // Swallowing only the repeats doesn't hide a key: Windows saw it go down.
        if verdict.swallow && !repeats {
            self.hidden.push(key);
        }
        verdict
    }

    fn decide(&mut self, key: u32, repeats: bool, now: u64) -> Verdict {
        let is_modifier = is_modifier(key);
        if matches!(key, LEFT_WIN | RIGHT_WIN) {
            if repeats {
                return PASS;
            }
            let others = self.down.iter().any(|c| *c != key);
            self.win_alone = self.taken.win && !others && !self.switching;
            // Without this, Windows would open its own Start on release.
            return Verdict { mask: self.win_alone, ..PASS };
        }
        self.win_alone = false;

        let alt = self.is_down([LEFT_ALT, RIGHT_ALT]);
        if self.switching {
            if is_modifier {
                return PASS;
            }
            let (shift, ctrl) = (self.shift(), self.ctrl());
            let event = Key::from_code(key, shift, ctrl).map(Event::ListKey);
            return Verdict { letters: event.is_none(), event, ..SWALLOW };
        }
        let with_win = self.is_down([LEFT_WIN, RIGHT_WIN]);
        if self.taken.alt_tab && key == TAB && alt && !with_win && !self.ctrl() {
            self.switching = true;
            let event = Some(Event::ListOpened { back: self.shift() });
            // Alt alone would open the menu of the window in front.
            return Verdict { mask: true, event, ..SWALLOW };
        }
        if self.taken.win_tab && key == TAB && with_win && !alt && !self.ctrl() {
            // Win was used for something, so its release must not open Start.
            let event = (!repeats).then_some(Event::Overview);
            return Verdict { mask: true, event, ..SWALLOW };
        }
        if self.taken.clips && key == V && with_win && !alt && !self.ctrl() && !self.shift() {
            let event = (!repeats).then_some(Event::ClipsKey);
            return Verdict { mask: true, event, ..SWALLOW };
        }
        if self.taken.numbers && (ZERO..=NINE).contains(&key) && with_win && !alt && !self.ctrl() {
            // Zero is at the end of the row, so it means the tenth app.
            let place = if key == ZERO { 9 } else { (key - ZERO - 1) as usize };
            let event = (!repeats).then_some(Event::Number { place, new: self.shift() });
            return Verdict { mask: true, event, ..SWALLOW };
        }
        // A key that Windows saw going down keeps going there.
        if self.opening.is_some_and(|until| now < until) && !is_modifier && !repeats {
            if self.ctrl() || alt {
                return PASS;
            }
            let event = Key::from_code(key, self.shift(), false).map(Event::Key);
            return Verdict { letters: event.is_none(), event, ..SWALLOW };
        }
        self.opening = None;
        if repeats && self.hidden.contains(&key) { SWALLOW } else { PASS }
    }

    pub fn release(&mut self, key: u32, now: u64) -> Verdict {
        let verdict = self.decide_release(key, now);
        let ends = matches!(key, LEFT_WIN | RIGHT_WIN) && std::mem::take(&mut self.borrowed);
        let loan = match (ends, &verdict.event) {
            (false, _) => Loan::Keep,
            (true, Some(_)) => Loan::PassOn,
            (true, None) => Loan::Return,
        };
        Verdict { loan, ..verdict }
    }

    fn decide_release(&mut self, key: u32, now: u64) -> Verdict {
        self.down.retain(|c| *c != key);
        let was_hidden = self.hidden.contains(&key);
        self.hidden.retain(|c| *c != key);
        if was_hidden {
            return SWALLOW;
        }
        match key {
            LEFT_WIN | RIGHT_WIN if std::mem::take(&mut self.win_alone) => {
                self.opening = Some(now + PATIENCE);
                Verdict { event: Some(Event::StartKey), ..PASS }
            }
            LEFT_ALT | RIGHT_ALT if self.switching => {
                self.switching = false;
                Verdict { event: Some(Event::ListChosen), ..PASS }
            }
            _ => PASS,
        }
    }
}

fn is_modifier(key: u32) -> bool {
    matches!(key, LEFT_WIN | RIGHT_WIN) || (LEFT_SHIFT..=RIGHT_ALT).contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u32 = 0x41;
    const ALL: Taken =
        Taken { win: true, alt_tab: true, win_tab: true, clips: true, numbers: true };

    #[test]
    fn a_tap_on_win_opens_start_and_windows_sees_both_halves() {
        let mut keys = Keyboard::new(ALL);
        assert_eq!(keys.press(LEFT_WIN, 0), Verdict { mask: true, ..PASS });
        assert_eq!(keys.press(LEFT_WIN, 30), PASS); // Held down, it repeats.
        let up = keys.release(LEFT_WIN, 60);
        assert_eq!(up, Verdict { event: Some(Event::StartKey), ..PASS });
    }

    #[test]
    fn win_with_another_key_or_a_click_stays_with_windows() {
        let mut keys = Keyboard::new(ALL);
        keys.press(LEFT_WIN, 0);
        assert_eq!(keys.press(A, 0), PASS);
        assert_eq!(keys.release(A, 0), PASS);
        assert_eq!(keys.release(LEFT_WIN, 0), PASS);
        keys.press(LEFT_WIN, 0);
        keys.mouse();
        assert_eq!(keys.release(LEFT_WIN, 0), PASS);
        // Win pressed while another key is down is a shortcut too.
        keys.press(LEFT_SHIFT, 0);
        assert_eq!(keys.press(LEFT_WIN, 0), PASS);
        assert_eq!(keys.release(LEFT_WIN, 0), PASS);
    }

    #[test]
    fn win_and_a_number_mean_an_app_on_the_bar() {
        let mut keys = Keyboard::new(ALL);
        for (key, place) in [(0x31, 0), (0x39, 8), (0x30, 9)] {
            keys.press(LEFT_WIN, 0);
            let event = Some(Event::Number { place, new: false });
            assert_eq!(keys.press(key, 0), Verdict { mask: true, event, ..SWALLOW });
            assert_eq!(keys.press(key, 0).event, None, "held down");
            assert_eq!(keys.release(key, 0), SWALLOW);
            assert_eq!(keys.release(LEFT_WIN, 0), PASS, "Start stays closed");
        }
        keys.press(LEFT_WIN, 0);
        keys.press(LEFT_SHIFT, 0);
        assert_eq!(keys.press(0x32, 0).event, Some(Event::Number { place: 1, new: true }));
        // The keypad, other modifiers and a number alone stay with Windows.
        let mut keys = Keyboard::new(ALL);
        assert_eq!(keys.press(0x31, 0), PASS);
        keys.press(LEFT_WIN, 0);
        assert_eq!(keys.press(0x61, 0), PASS);
        keys.press(LEFT_CTRL, 0);
        assert_eq!(keys.press(0x32, 0), PASS);
        let mut keys = Keyboard::new(Taken { numbers: false, ..ALL });
        keys.press(LEFT_WIN, 0);
        assert_eq!(keys.press(0x31, 0), PASS);
    }

    #[test]
    fn letters_right_after_win_go_to_start() {
        let mut keys = Keyboard::new(ALL);
        keys.press(LEFT_WIN, 0);
        keys.release(LEFT_WIN, 10);
        assert_eq!(keys.press(A, 20), Verdict { letters: true, ..SWALLOW });
        let down = keys.press(DOWN, 25);
        assert_eq!(down, Verdict { event: Some(Event::Key(Key::Down)), ..SWALLOW });
        keys.start_is_ready();
        // The release of a hidden press stays hidden, and new keys pass.
        assert_eq!(keys.release(A, 30), SWALLOW);
        assert_eq!(keys.release(DOWN, 30), SWALLOW);
        assert_eq!(keys.press(A, 40), PASS);
        // If Start never answers, the keyboard is free again by itself.
        keys.release(A, 50);
        keys.press(LEFT_WIN, 100);
        keys.release(LEFT_WIN, 110);
        assert_eq!(keys.press(A, 110 + PATIENCE), PASS);
    }

    #[test]
    fn alt_tab_and_typing_while_alt_is_down() {
        let mut keys = Keyboard::new(ALL);
        assert_eq!(keys.press(LEFT_ALT, 0), PASS);
        let open = keys.press(TAB, 0);
        let event = Some(Event::ListOpened { back: false });
        assert_eq!(open, Verdict { mask: true, event, ..SWALLOW });
        assert_eq!(keys.press(TAB, 0).event, Some(Event::ListKey(Key::Tab)));
        assert_eq!(keys.release(TAB, 0), SWALLOW);
        assert_eq!(keys.press(LEFT_SHIFT, 0), PASS);
        assert_eq!(keys.press(TAB, 0).event, Some(Event::ListKey(Key::BackTab)));
        assert_eq!(keys.release(LEFT_SHIFT, 0), PASS);
        assert_eq!(keys.release(TAB, 0), SWALLOW);
        assert_eq!(keys.press(A, 0), Verdict { letters: true, ..SWALLOW });
        assert_eq!(keys.release(LEFT_ALT, 0), Verdict { event: Some(Event::ListChosen), ..PASS });
        assert_eq!(keys.release(A, 0), SWALLOW);
        assert_eq!(keys.press(A, 0), PASS);
    }

    #[test]
    fn win_v_shows_what_was_copied_and_only_that() {
        let mut keys = Keyboard::new(ALL);
        keys.press(LEFT_WIN, 0);
        let event = Some(Event::ClipsKey);
        assert_eq!(keys.press(V, 0), Verdict { mask: true, event, ..SWALLOW });
        assert_eq!(keys.release(V, 0), SWALLOW);
        assert_eq!(keys.release(LEFT_WIN, 0), PASS, "Start stays closed");
        let mut keys = Keyboard::new(Taken { clips: false, ..ALL });
        keys.press(LEFT_WIN, 0);
        assert_eq!(keys.press(V, 0), PASS);
    }

    #[test]
    fn win_works_over_a_program_with_administrator_rights() {
        let borrowed = |taken| {
            let mut keys = Keyboard::new(taken);
            keys.borrowed(LEFT_WIN);
            assert_eq!(keys.press(LEFT_WIN, 30), PASS, "it repeats while it is down");
            keys
        };
        let up = borrowed(ALL).release(LEFT_WIN, 60);
        assert_eq!(up, Verdict { event: Some(Event::StartKey), loan: Loan::PassOn, ..PASS });

        // A shortcut of Windows works on the program, so that needs the focus.
        let mut keys = borrowed(ALL);
        assert_eq!(keys.press(LEFT_SHIFT, 0), PASS);
        assert_eq!(keys.press(A, 0), Verdict { loan: Loan::Return, ..PASS });
        assert_eq!(keys.release(A, 0), PASS);
        assert_eq!(keys.release(LEFT_WIN, 0), PASS, "it was returned already");

        // Cuttlebar's own shortcuts work there too.
        let mut keys = borrowed(ALL);
        let event = Some(Event::Number { place: 1, new: false });
        let verdict = Verdict { mask: true, event, loan: Loan::PassOn, ..SWALLOW };
        assert_eq!(keys.press(0x32, 0), verdict);
        assert_eq!(keys.release(LEFT_WIN, 0), PASS);

        // Win and a click.
        let mut keys = borrowed(ALL);
        keys.mouse();
        assert_eq!(keys.release(LEFT_WIN, 0), Verdict { loan: Loan::Return, ..PASS });
    }

    #[test]
    fn a_key_that_went_up_unheard_is_forgotten() {
        // This opens Task Manager, and the hook doesn't hear the keys go up.
        let mut keys = Keyboard::new(ALL);
        for key in [LEFT_CTRL, LEFT_SHIFT, ESCAPE] {
            assert_eq!(keys.press(key, 0), PASS);
        }
        keys.forget_released(|_| false);
        assert_eq!(keys.press(LEFT_WIN, 900), Verdict { mask: true, ..PASS });
        assert_eq!(keys.release(LEFT_WIN, 950).event, Some(Event::StartKey));

        // Win+L: on the way back, a number is only a number.
        let mut keys = Keyboard::new(ALL);
        keys.press(LEFT_WIN, 0);
        keys.press(0x4C, 0);
        keys.forget_released(|_| false);
        assert_eq!(keys.press(0x31, 900), PASS);

        // Windows doesn't know about a hidden key, so its answer doesn't count.
        let mut keys = Keyboard::new(ALL);
        keys.press(LEFT_WIN, 0);
        keys.press(0x31, 0);
        keys.forget_released(|key| key == LEFT_WIN);
        assert_eq!(keys.press(0x31, 0).event, None, "it only repeats");
        assert_eq!(keys.release(0x31, 0), SWALLOW);
    }

    #[test]
    fn a_switch_gives_the_key_back() {
        let mut keys = Keyboard::new(Taken::default());
        for key in [LEFT_WIN, LEFT_ALT, TAB, A] {
            assert_eq!(keys.press(key, 0), PASS);
        }
        for key in [TAB, A, LEFT_ALT, LEFT_WIN] {
            assert_eq!(keys.release(key, 0), PASS);
        }
        assert!(!Taken::default().any() && ALL.any());
    }

    /// Thousands of random key presses, and Windows' view stays consistent.
    #[test]
    fn no_key_ever_gets_stuck() {
        let codes = [LEFT_WIN, RIGHT_WIN, LEFT_ALT, RIGHT_ALT, TAB, LEFT_SHIFT, LEFT_CTRL, A, DOWN];
        let mut random = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |most: usize| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            random as usize % most
        };
        for _ in 0..300 {
            let mut keys = Keyboard::new(ALL);
            let (mut held, mut seen) = (Vec::new(), Vec::new());
            for now in 0..200 {
                match next(20) {
                    0 => keys.start_is_ready(),
                    1 => keys.list_is_closed(),
                    2 => keys.mouse(),
                    _ => {}
                }
                let key = codes[next(codes.len())];
                if held.contains(&key) && next(3) > 0 {
                    held.retain(|k| *k != key);
                    let known = seen.contains(&key);
                    // Windows hears about a release exactly if it saw the press.
                    assert_eq!(!keys.release(key, now * 10).swallow, known);
                    seen.retain(|k| *k != key);
                } else {
                    let first = !held.contains(&key);
                    let passes = !keys.press(key, now * 10).swallow;
                    if first {
                        held.push(key);
                        if passes {
                            seen.push(key);
                        }
                    }
                }
            }
        }
    }
}
