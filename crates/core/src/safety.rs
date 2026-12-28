//! The order of steps before the taskbar may be hidden.
//!
//! The steps themselves are behind a trait. Full mode does them for real,
//! `--try` only reports them, and the tests record them.

use std::fmt;

use crate::cli::Mode;
use crate::guard::{GuardNote, ProcessIdentity};
use crate::taskbar::{RestorePlan, SavedState, TaskbarState, restore_plan};

pub trait SafetySteps {
    fn read_taskbar(&mut self) -> Result<TaskbarState, String>;
    fn load_saved(&mut self) -> Option<SavedState>;
    /// Must not return before the file is on the disk.
    fn save(&mut self, state: &SavedState) -> Result<(), String>;
    fn forget_saved(&mut self);
    /// Returns once the guard is watching.
    fn start_guard(&mut self) -> Result<GuardNote, String>;
    /// Makes the next login bring the taskbar back if everything dies at once.
    fn arm_login_restore(&mut self) -> Result<(), String>;
    fn disarm_login_restore(&mut self);
    fn hide(&mut self) -> Result<(), String>;
    fn restore(&mut self, plan: RestorePlan) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    AlreadyHidden,
    GuardTied,
    Failed(&'static str, String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyHidden => write!(
                f,
                "another program is already hiding the taskbar, so its normal state can't be saved. \
                 Close that program first."
            ),
            Self::GuardTied => write!(
                f,
                "the program that started this app can end the guard together with it. \
                 Start it from Explorer or a normal terminal."
            ),
            Self::Failed(step, why) => write!(f, "{step} failed: {why}"),
        }
    }
}

/// Runs the steps in order. When a step fails, no later step happens and the
/// earlier ones are undone.
///
/// In `--try` the two refusals are returned as notes, because nothing gets hidden.
pub fn enter(
    steps: &mut dyn SafetySteps,
    mode: Mode,
    main: ProcessIdentity,
) -> Result<Vec<Refusal>, Refusal> {
    let mut notes = Vec::new();
    let failed = |step| move |why| Refusal::Failed(step, why);

    let mut live = steps.read_taskbar().map_err(failed("reading the taskbar"))?;

    // A file from a crashed run holds the real original state. Never overwrite
    // it: bring that state back first, then start fresh.
    if let Some(old) = steps.load_saved() {
        steps
            .restore(restore_plan(Some(&old), live))
            .map_err(failed("restoring after an earlier crash"))?;
        steps.forget_saved();
        live = steps.read_taskbar().map_err(failed("reading the taskbar"))?;
    }

    if !live.visible {
        match mode {
            Mode::Full => return Err(Refusal::AlreadyHidden),
            Mode::Try => notes.push(Refusal::AlreadyHidden),
        }
    }

    steps.save(&SavedState::new(live, main)).map_err(failed("saving the taskbar state"))?;

    let note = match steps.start_guard() {
        Ok(note) => note,
        Err(why) => {
            steps.forget_saved();
            return Err(Refusal::Failed("starting the guard", why));
        }
    };
    if note.tied {
        match mode {
            Mode::Full => {
                steps.forget_saved();
                return Err(Refusal::GuardTied);
            }
            Mode::Try => notes.push(Refusal::GuardTied),
        }
    }

    if let Err(why) = steps.arm_login_restore() {
        steps.forget_saved();
        return Err(Refusal::Failed("preparing the login restore", why));
    }

    if let Err(why) = steps.hide() {
        leave(steps).map_err(failed("restoring after a failed hide"))?;
        return Err(Refusal::Failed("hiding the taskbar", why));
    }
    Ok(notes)
}

/// Brings the taskbar back. The file is only removed once that worked, so a
/// failure leaves it for the guard and for `--restore`.
pub fn leave(steps: &mut dyn SafetySteps) -> Result<(), String> {
    let saved = steps.load_saved();
    let live = steps.read_taskbar()?;
    steps.restore(restore_plan(saved.as_ref(), live))?;
    steps.forget_saved();
    steps.disarm_login_restore();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: ProcessIdentity = ProcessIdentity { pid: 5, created: 6 };

    /// Behaves like a taskbar and writes down every step.
    struct Fake {
        live: TaskbarState,
        file: Option<SavedState>,
        log: Vec<&'static str>,
        fail: &'static str,
        tied: bool,
    }

    impl Fake {
        fn new(visible: bool, auto_hide: bool) -> Self {
            let live = TaskbarState { visible, auto_hide };
            Self { live, file: None, log: vec![], fail: "", tied: false }
        }
        fn step(&mut self, name: &'static str) -> Result<(), String> {
            self.log.push(name);
            if self.fail == name { Err("test".into()) } else { Ok(()) }
        }
    }

    impl SafetySteps for Fake {
        fn read_taskbar(&mut self) -> Result<TaskbarState, String> {
            self.step("read").map(|()| self.live)
        }
        fn load_saved(&mut self) -> Option<SavedState> {
            self.file.clone()
        }
        fn save(&mut self, state: &SavedState) -> Result<(), String> {
            self.step("save")?;
            self.file = Some(state.clone());
            Ok(())
        }
        fn forget_saved(&mut self) {
            self.log.push("forget");
            self.file = None;
        }
        fn start_guard(&mut self) -> Result<GuardNote, String> {
            self.step("guard").map(|()| GuardNote { guard: ME, tied: self.tied })
        }
        fn arm_login_restore(&mut self) -> Result<(), String> {
            self.step("arm")
        }
        fn disarm_login_restore(&mut self) {
            self.log.push("disarm");
        }
        fn hide(&mut self) -> Result<(), String> {
            self.live = TaskbarState { visible: false, auto_hide: true };
            self.step("hide")
        }
        fn restore(&mut self, plan: RestorePlan) -> Result<(), String> {
            self.step("restore")?;
            self.live.visible |= plan.show;
            self.live.auto_hide = plan.auto_hide.unwrap_or(self.live.auto_hide);
            Ok(())
        }
    }

    #[test]
    fn hiding_comes_last() {
        let mut fake = Fake::new(true, true);
        assert_eq!(enter(&mut fake, Mode::Full, ME), Ok(vec![]));
        assert_eq!(fake.log, ["read", "save", "guard", "arm", "hide"]);
        assert!(fake.file.unwrap().auto_hide);
    }

    #[test]
    fn nothing_is_hidden_when_an_earlier_step_fails() {
        for step in ["read", "save", "guard", "arm"] {
            let mut fake = Fake::new(true, false);
            fake.fail = step;
            assert!(enter(&mut fake, Mode::Full, ME).is_err(), "{step}");
            assert!(!fake.log.contains(&"hide"), "{step}");
            assert!(fake.live.visible, "{step}");
            assert_eq!(fake.file, None, "{step}");
        }
    }

    #[test]
    fn a_failed_hide_is_undone() {
        let mut fake = Fake::new(true, false);
        fake.fail = "hide";
        assert!(enter(&mut fake, Mode::Full, ME).is_err());
        assert_eq!(fake.live, TaskbarState { visible: true, auto_hide: false });
        assert_eq!(fake.file, None);
        assert_eq!(fake.log.last(), Some(&"disarm"));
    }

    #[test]
    fn full_mode_refuses_when_someone_else_hides_the_taskbar() {
        let mut fake = Fake::new(false, false);
        assert_eq!(enter(&mut fake, Mode::Full, ME), Err(Refusal::AlreadyHidden));
        assert_eq!(fake.log, ["read"]);
    }

    #[test]
    fn full_mode_refuses_when_the_guard_can_be_killed_with_us() {
        let mut fake = Fake::new(true, false);
        fake.tied = true;
        assert_eq!(enter(&mut fake, Mode::Full, ME), Err(Refusal::GuardTied));
        assert!(!fake.log.contains(&"hide"));
        assert_eq!(fake.file, None);
    }

    #[test]
    fn try_mode_only_notes_what_full_mode_would_refuse() {
        let mut fake = Fake::new(false, false);
        fake.tied = true;
        let notes = enter(&mut fake, Mode::Try, ME).unwrap();
        assert_eq!(notes, [Refusal::AlreadyHidden, Refusal::GuardTied]);
    }

    #[test]
    fn a_leftover_file_is_restored_before_anything_is_saved() {
        // Crashed while hidden: the live state is ours, the file has the real one.
        let mut fake = Fake::new(false, true);
        fake.file = Some(SavedState {
            version: SavedState::VERSION,
            auto_hide: false,
            main: ProcessIdentity { pid: 1, created: 1 },
        });
        enter(&mut fake, Mode::Full, ME).unwrap();
        assert_eq!(fake.log, ["read", "restore", "forget", "read", "save", "guard", "arm", "hide"]);
        let file = fake.file.unwrap();
        assert!(!file.auto_hide, "must not save our own auto-hide as the original");
        assert_eq!(file.main, ME);
    }

    #[test]
    fn leaving_puts_everything_back() {
        for auto_hide in [false, true] {
            let mut fake = Fake::new(true, auto_hide);
            enter(&mut fake, Mode::Full, ME).unwrap();
            leave(&mut fake).unwrap();
            assert_eq!(fake.live, TaskbarState { visible: true, auto_hide });
            assert_eq!(fake.file, None);
        }
    }

    #[test]
    fn a_failed_restore_keeps_the_file_for_the_guard() {
        let mut fake = Fake::new(true, true);
        enter(&mut fake, Mode::Full, ME).unwrap();
        fake.fail = "restore";
        assert!(leave(&mut fake).is_err());
        assert!(fake.file.is_some());
        assert!(!fake.log.contains(&"disarm"));
    }
}
