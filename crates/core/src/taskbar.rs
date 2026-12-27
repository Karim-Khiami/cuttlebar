//! The Windows taskbar's state: what we save, and what a restore should do.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::guard::ProcessIdentity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarState {
    /// Every taskbar window is showing.
    pub visible: bool,
    pub auto_hide: bool,
}

/// Written to disk before the taskbar is hidden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedState {
    pub version: u32,
    pub auto_hide: bool,
    /// The process that hid the taskbar.
    pub main: ProcessIdentity,
}

impl SavedState {
    pub const VERSION: u32 = 1;

    pub fn new(state: TaskbarState, main: ProcessIdentity) -> Self {
        Self { version: Self::VERSION, auto_hide: state.auto_hide, main }
    }

    pub fn to_text(&self) -> String {
        toml::to_string(self).expect("plain numbers and booleans always serialize")
    }

    /// `None` for a damaged file or one from another version.
    pub fn from_text(text: &str) -> Option<Self> {
        toml::from_str::<Self>(text).ok().filter(|s| s.version == Self::VERSION)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestorePlan {
    pub show: bool,
    /// `None` leaves the setting alone.
    pub auto_hide: Option<bool>,
}

impl RestorePlan {
    pub const NOTHING: Self = Self { show: false, auto_hide: None };
}

/// The taskbar always ends up visible. The saved state only decides about auto-hide.
pub fn restore_plan(saved: Option<&SavedState>, live: TaskbarState) -> RestorePlan {
    match (saved, live.visible) {
        (Some(saved), _) => RestorePlan { show: true, auto_hide: Some(saved.auto_hide) },
        // We don't know what the setting was. A taskbar that stays in view is the safe result.
        (None, false) => RestorePlan { show: true, auto_hide: Some(false) },
        (None, true) => RestorePlan::NOTHING,
    }
}

/// Explorer shows its taskbar again a few times in its own animations, and we
/// hide it each time. If that doesn't end, another program wants it visible, and
/// two programs must not fight.
#[derive(Debug, Default)]
pub struct RehideLimiter {
    recent: VecDeque<u64>,
}

impl RehideLimiter {
    pub const MAX: usize = 60;
    pub const WINDOW_MS: u64 = 10_000;

    /// `true` if it is still fine to hide the taskbar again at this moment.
    pub fn allow(&mut self, now_ms: u64) -> bool {
        while self.recent.front().is_some_and(|t| now_ms.saturating_sub(*t) > Self::WINDOW_MS) {
            self.recent.pop_front();
        }
        self.recent.push_back(now_ms);
        self.recent.len() <= Self::MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: ProcessIdentity = ProcessIdentity { pid: 1, created: 2 };

    fn live(visible: bool, auto_hide: bool) -> TaskbarState {
        TaskbarState { visible, auto_hide }
    }

    #[test]
    fn a_saved_state_always_shows_and_puts_auto_hide_back() {
        for auto_hide in [false, true] {
            let saved = SavedState::new(live(true, auto_hide), MAIN);
            for now in [live(false, true), live(true, false), live(true, true)] {
                let plan = restore_plan(Some(&saved), now);
                assert_eq!(plan, RestorePlan { show: true, auto_hide: Some(auto_hide) });
            }
        }
    }

    #[test]
    fn without_a_file_a_hidden_taskbar_comes_back_and_stays() {
        let plan = restore_plan(None, live(false, true));
        assert_eq!(plan, RestorePlan { show: true, auto_hide: Some(false) });
    }

    #[test]
    fn without_a_file_a_visible_taskbar_is_left_alone() {
        assert_eq!(restore_plan(None, live(true, true)), RestorePlan::NOTHING);
        assert_eq!(restore_plan(None, live(true, false)), RestorePlan::NOTHING);
    }

    #[test]
    fn file_round_trip_and_damage() {
        let saved = SavedState::new(live(true, true), MAIN);
        assert_eq!(SavedState::from_text(&saved.to_text()), Some(saved.clone()));
        assert_eq!(SavedState::from_text(""), None);
        assert_eq!(SavedState::from_text("version = 1\nauto_hi"), None);
        let newer = saved.to_text().replace("version = 1", "version = 2");
        assert_eq!(SavedState::from_text(&newer), None);
    }

    #[test]
    fn hiding_again_stops_when_it_never_ends() {
        let mut limiter = RehideLimiter::default();
        for i in 0..RehideLimiter::MAX as u64 {
            assert!(limiter.allow(i * 10));
        }
        assert!(!limiter.allow(600));
        // Much later it is fine again.
        assert!(limiter.allow(600 + RehideLimiter::WINDOW_MS + 1));
    }
}
