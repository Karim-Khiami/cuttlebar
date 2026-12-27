//! What the guard does when the main process ends.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::cli::Mode;

/// A process ID alone is not enough: Windows hands the same number to a new
/// process later. Together with the creation time it is unique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    /// `FILETIME` as one number.
    pub created: u64,
}

impl fmt::Display for ProcessIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.pid, self.created)
    }
}

impl FromStr for ProcessIdentity {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let parsed = s.split_once(':').and_then(|(pid, created)| {
            Some(Self { pid: pid.parse().ok()?, created: created.parse().ok()? })
        });
        parsed.ok_or(format!("not a process identity: {s}"))
    }
}

/// What the guard writes down for the main process before it says "ready".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardNote {
    pub guard: ProcessIdentity,
    /// The program that started the app could end both of them together.
    pub tied: bool,
}

impl GuardNote {
    pub fn to_text(&self) -> String {
        toml::to_string(self).expect("plain numbers and booleans always serialize")
    }

    pub fn from_text(text: &str) -> Option<Self> {
        toml::from_str(text).ok()
    }
}

/// The innermost job object that the guard is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardJob {
    None,
    /// Windows didn't say.
    Unknown,
    Limits {
        /// Processes in it may start others outside of it.
        leaving_allowed: bool,
        /// Everything in it ends when its owner ends.
        ends_with_owner: bool,
    },
}

/// Could the program that started the app end the guard through a job object?
///
/// Being in a job is normal: Windows 11 keeps all apps of a login session in
/// one. The guard is started with the request to leave its jobs, and Windows
/// takes it out of each one up to the first that forbids leaving. So if the
/// innermost job forbids it, that is where the guard got stuck. If it allows
/// it, Windows put the guard there after the start, and every other job is gone.
pub fn is_tied(job: GuardJob) -> bool {
    match job {
        GuardJob::None => false,
        GuardJob::Unknown => true,
        GuardJob::Limits { leaving_allowed, ends_with_owner } => {
            !leaving_allowed || ends_with_owner
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterMain {
    /// The main process cleaned up by itself.
    Nothing,
    /// `--try`: write down that a restore would happen now.
    Report,
    Restore,
}

pub fn after_main_ended(mode: Mode, exit_code: u32, state_file_exists: bool) -> AfterMain {
    match (mode, exit_code, state_file_exists) {
        // Nothing to undo. Acting anyway could disturb a program that was
        // started right after us and hides the taskbar for its own reasons.
        (_, 0, false) => AfterMain::Nothing,
        (Mode::Try, ..) => AfterMain::Report,
        (Mode::Full, ..) => AfterMain::Restore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_exit_needs_nothing() {
        assert_eq!(after_main_ended(Mode::Full, 0, false), AfterMain::Nothing);
        assert_eq!(after_main_ended(Mode::Try, 0, false), AfterMain::Nothing);
    }

    #[test]
    fn any_other_end_restores_in_full_mode() {
        assert_eq!(after_main_ended(Mode::Full, 1, true), AfterMain::Restore);
        assert_eq!(after_main_ended(Mode::Full, 101, false), AfterMain::Restore);
        // Exit code 0 but the state is still there: the cleanup did not finish.
        assert_eq!(after_main_ended(Mode::Full, 0, true), AfterMain::Restore);
    }

    #[test]
    fn try_mode_never_restores() {
        for code in [0, 1, 101, 0xC000_0005] {
            for exists in [false, true] {
                assert_ne!(after_main_ended(Mode::Try, code, exists), AfterMain::Restore);
            }
        }
    }

    #[test]
    fn only_a_job_that_it_could_not_leave_ties_the_guard() {
        let limits = |leaving_allowed, ends_with_owner| {
            is_tied(GuardJob::Limits { leaving_allowed, ends_with_owner })
        };
        assert!(!limits(true, false), "the job that Windows keeps for the session");
        assert!(limits(false, false), "stuck in the job of a terminal or an editor");
        assert!(limits(false, true) && limits(true, true));
        assert!(!is_tied(GuardJob::None));
        assert!(is_tied(GuardJob::Unknown));
    }

    #[test]
    fn note_round_trip() {
        let guard = ProcessIdentity { pid: 42, created: 133_000_000_000_000_000 };
        let note = GuardNote { guard, tied: true };
        assert_eq!(GuardNote::from_text(&note.to_text()), Some(note));
        assert_eq!(GuardNote::from_text("tied = true"), None);
    }

    #[test]
    fn identity_round_trip() {
        let id = ProcessIdentity { pid: 42, created: 133_000_000_000_000_000 };
        assert_eq!(id.to_string().parse::<ProcessIdentity>().unwrap(), id);
        assert!("42".parse::<ProcessIdentity>().is_err());
        assert!("x:1".parse::<ProcessIdentity>().is_err());
    }
}
