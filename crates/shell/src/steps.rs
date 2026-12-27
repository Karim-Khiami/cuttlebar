//! The safety steps, for real and as a rehearsal.

use std::fs;
use std::sync::OnceLock;
use std::time::Duration;

use bar_core::app::APP_NAME;
use bar_core::cli::Mode;
use bar_core::guard::{GuardNote, ProcessIdentity};
use bar_core::safety::SafetySteps;
use bar_core::taskbar::{RestorePlan, SavedState, TaskbarState};
use bar_platform::autostart::{self, RunKey};
use bar_platform::taskbar::{self, with_timeout};
use bar_platform::{files, log};

use crate::guard;
use crate::paths::{Paths, forget};

const READ_LIMIT: Duration = Duration::from_secs(5);
/// A restore waits up to 30 seconds for Explorer by itself.
const RESTORE_LIMIT: Duration = Duration::from_secs(35);

pub struct Steps<'a> {
    pub paths: &'a Paths,
    pub mode: Mode,
    pub main: ProcessIdentity,
    pub trial: bool,
}

pub fn read_taskbar() -> Result<TaskbarState, String> {
    with_timeout(READ_LIMIT, taskbar::read)
}

/// The first of two ways to hide the taskbar. The other one is `hide_again`. It can't be reached in `--try`.
fn hide_taskbar(mode: Mode) -> Result<(), String> {
    match mode {
        Mode::Full => with_timeout(READ_LIMIT, taskbar::hide),
        Mode::Try => {
            log::write("try: the taskbar would be hidden now");
            Ok(())
        }
    }
}

pub fn load_saved(paths: &Paths, mode: Mode) -> Option<SavedState> {
    SavedState::from_text(&fs::read_to_string(paths.saved_state(mode)).ok()?)
}

fn login_restore_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| format!("{APP_NAME}Restore"))
}

pub fn disarm_login_restore() {
    if let Err(why) = autostart::remove(RunKey::NextLogin, login_restore_name()) {
        log::write(&why);
    }
}

impl Steps<'_> {
    /// Hides the taskbar again after Explorer has shown it.
    pub fn hide_again(&mut self) -> Result<(), String> {
        match self.mode {
            Mode::Full => with_timeout(READ_LIMIT, taskbar::hide_again),
            Mode::Try => Ok(()),
        }
    }
}

impl SafetySteps for Steps<'_> {
    fn read_taskbar(&mut self) -> Result<TaskbarState, String> {
        let state = read_taskbar()?;
        log::write(&format!("taskbar: visible={} auto_hide={}", state.visible, state.auto_hide));
        Ok(state)
    }

    fn load_saved(&mut self) -> Option<SavedState> {
        load_saved(self.paths, self.mode)
    }

    fn save(&mut self, state: &SavedState) -> Result<(), String> {
        files::write_safely(&self.paths.saved_state(self.mode), &state.to_text())
    }

    fn forget_saved(&mut self) {
        forget(&self.paths.saved_state(self.mode));
    }

    fn start_guard(&mut self) -> Result<GuardNote, String> {
        guard::start(self.paths, self.mode, self.main, self.trial)
    }

    fn arm_login_restore(&mut self) -> Result<(), String> {
        let entry = self.paths.login_entry(login_restore_name(), &["--restore", "--after-login"]);
        match self.mode {
            Mode::Full => autostart::write(RunKey::NextLogin, &entry),
            Mode::Try => {
                log::write(&format!("try: the next login would run {}", entry.value));
                Ok(())
            }
        }
    }

    fn disarm_login_restore(&mut self) {
        if self.mode == Mode::Full {
            disarm_login_restore();
        }
    }

    fn hide(&mut self) -> Result<(), String> {
        hide_taskbar(self.mode)
    }

    fn restore(&mut self, plan: RestorePlan) -> Result<(), String> {
        restore_taskbar(self.mode, plan)
    }
}

/// The only way to `taskbar::restore`. In `--try` it only reports.
pub fn restore_taskbar(mode: Mode, plan: RestorePlan) -> Result<(), String> {
    match mode {
        Mode::Full => {
            log::write(&format!("restoring the taskbar: {plan:?}"));
            with_timeout(RESTORE_LIMIT, move || taskbar::restore(plan))
        }
        Mode::Try => {
            log::write(&format!("try: would restore now: {plan:?}"));
            Ok(())
        }
    }
}
