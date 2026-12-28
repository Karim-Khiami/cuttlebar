//! Switching from the other shell (WacOS) to this app, and back.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Names that belong to WacOS. Nothing else in the app knows them.
pub mod other {
    pub const NAME: &str = "WacOS";
    pub const SHELL_EXE: &str = "WacOSShell.exe";
    /// Its own on/off program. It asks the shell to quit, or starts it.
    pub const TOGGLE_EXE: &str = "WacOSSwitch.exe";
    /// Watches the shell and cleans up after it.
    pub const WATCHER_EXE: &str = "WacOSRescue.exe";
    pub const AUTOSTART_NAME: &str = "WacOSLocal";
}

pub const CLOSE_TIMEOUT_MS: u32 = 10_000;
pub const TRIAL_SECONDS: u32 = 30;

/// One value in the registry's `Run` key, kept exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutostartEntry {
    pub name: String,
    pub value: String,
    /// `REG_EXPAND_SZ` instead of `REG_SZ`.
    pub expand: bool,
}

/// How the other shell was set up. Written before anything is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchRecord {
    pub version: u32,
    pub shell_path: String,
    pub was_running: bool,
    pub autostart: Option<AutostartEntry>,
}

impl SwitchRecord {
    pub const VERSION: u32 = 1;

    pub fn to_text(&self) -> String {
        toml::to_string(self).expect("strings and booleans always serialize")
    }

    pub fn from_text(text: &str) -> Option<Self> {
        toml::from_str::<Self>(text).ok().filter(|r| r.version == Self::VERSION)
    }
}

/// Everything a switch can do to the PC. There is a real version, a `--dry-run`
/// version that only prints, and one for the tests.
pub trait SwitchSteps {
    fn find_other(&mut self) -> Option<SwitchRecord>;
    fn load_record(&mut self) -> Option<SwitchRecord>;
    fn save_record(&mut self, record: &SwitchRecord) -> Result<(), String>;
    fn forget_record(&mut self);
    /// Asks politely. Never ends the process by force.
    fn ask_other_to_close(&mut self, record: &SwitchRecord) -> Result<(), String>;
    /// `true` once it has ended.
    fn wait_for_other_to_close(&mut self) -> bool;
    fn wait_for_taskbar(&mut self) -> bool;
    /// Starts this app with the "Keep?" question. `true` once its bar is up.
    fn start_app(&mut self) -> Result<(), String>;
    /// Closes this app and its guard. Only here is force allowed: they are ours.
    fn stop_app(&mut self) -> Result<(), String>;
    fn restore_taskbar(&mut self) -> Result<(), String>;
    fn start_other(&mut self, record: &SwitchRecord) -> Result<(), String>;
    fn write_autostart(&mut self, entry: &AutostartEntry) -> Result<(), String>;
    fn remove_autostart(&mut self, name: &str) -> Result<(), String>;
    /// The autostart entry of this app.
    fn own_autostart(&self) -> AutostartEntry;
    fn add_undo_shortcut(&mut self) -> Result<(), String>;
    fn remove_undo_shortcut(&mut self);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchError {
    OtherNotFound,
    AlreadySwitched,
    NothingToUndo,
    OtherStaysOpen,
    TaskbarMissing,
    Failed(&'static str, String),
}

impl fmt::Display for SwitchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = other::NAME;
        match self {
            Self::OtherNotFound => {
                write!(f, "{name} was not found. Start it once, then try again.")
            }
            Self::AlreadySwitched => {
                write!(f, "already switched. Use --undo to go back to {name}.")
            }
            Self::NothingToUndo => write!(f, "nothing to undo: {name} is running."),
            Self::OtherStaysOpen => write!(
                f,
                "{name} did not close in {} seconds. Nothing was changed.",
                CLOSE_TIMEOUT_MS / 1000
            ),
            Self::TaskbarMissing => write!(
                f,
                "{name} closed, but the Windows taskbar did not come back. {name} was started again."
            ),
            Self::Failed(step, why) => write!(f, "{step} failed: {why}"),
        }
    }
}

pub fn switch(steps: &mut dyn SwitchSteps) -> Result<(), SwitchError> {
    if steps.load_record().is_some() {
        return Err(SwitchError::AlreadySwitched);
    }
    let record = steps.find_other().ok_or(SwitchError::OtherNotFound)?;
    steps.save_record(&record).map_err(|e| SwitchError::Failed("saving the way back", e))?;
    if let Err(why) = steps.add_undo_shortcut() {
        steps.forget_record();
        return Err(SwitchError::Failed("adding the undo shortcut", why));
    }

    if record.was_running {
        let asked = steps.ask_other_to_close(&record);
        if asked.is_err() || !steps.wait_for_other_to_close() {
            steps.remove_undo_shortcut();
            steps.forget_record();
            return Err(match asked {
                Err(why) => SwitchError::Failed("asking it to close", why),
                Ok(()) => SwitchError::OtherStaysOpen,
            });
        }
    }
    if !steps.wait_for_taskbar() {
        undo_with(steps, &record);
        return Err(SwitchError::TaskbarMissing);
    }
    if let Err(why) = steps.start_app() {
        undo_with(steps, &record);
        return Err(SwitchError::Failed("starting the app", why));
    }
    Ok(())
}

/// The user clicked "Keep": from now on this app starts at login.
/// The other entry is in the record, so an undo can write it back.
pub fn keep(steps: &mut dyn SwitchSteps) -> Result<(), String> {
    let record = steps.load_record().ok_or("the record of the switch is missing")?;
    let Some(entry) = record.autostart else {
        return Ok(()); // It did not start at login, so this app doesn't either.
    };
    let own = steps.own_autostart();
    steps.write_autostart(&own)?;
    steps.remove_autostart(&entry.name)
}

/// Goes back. Returns the steps that failed; the others still ran.
pub fn undo(steps: &mut dyn SwitchSteps) -> Result<Vec<String>, SwitchError> {
    let record = match steps.load_record() {
        Some(record) => record,
        // The record is lost. Going on is only right if the other shell is
        // closed: a restore would show the taskbar that it hides.
        None => match steps.find_other().ok_or(SwitchError::OtherNotFound)? {
            found if found.was_running => return Err(SwitchError::NothingToUndo),
            found => found,
        },
    };
    Ok(undo_with(steps, &record))
}

fn undo_with(steps: &mut dyn SwitchSteps, record: &SwitchRecord) -> Vec<String> {
    let mut problems = Vec::new();
    let mut check = |step: &str, result: Result<(), String>| {
        if let Err(why) = result {
            problems.push(format!("{step}: {why}"));
        }
    };
    // The app and its guard must be gone before the other shell starts, or the
    // guard could show the taskbar that the other shell has just hidden.
    check("closing the app", steps.stop_app());
    check("restoring the taskbar", steps.restore_taskbar());
    if let Some(entry) = &record.autostart {
        check("restoring autostart", steps.write_autostart(entry));
    }
    let own = steps.own_autostart().name;
    check("removing own autostart", steps.remove_autostart(&own));
    let started = steps.start_other(record);
    let other_is_back = started.is_ok();
    check("starting the other shell", started);
    if other_is_back {
        steps.remove_undo_shortcut();
        steps.forget_record();
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        record: Option<SwitchRecord>,
        other_running: bool,
        app_running: bool,
        run_key: Vec<AutostartEntry>,
        shortcut: bool,
        closes: bool,
        taskbar_returns: bool,
        fail: &'static str,
        log: Vec<String>,
    }

    fn entry(name: &str, value: &str) -> AutostartEntry {
        AutostartEntry { name: name.into(), value: value.into(), expand: false }
    }

    impl Fake {
        fn new() -> Self {
            Self {
                record: None,
                other_running: true,
                app_running: false,
                run_key: vec![entry("WacOSLocal", "\"C:\\w\\WacOSShell.exe\"")],
                shortcut: false,
                closes: true,
                taskbar_returns: true,
                fail: "",
                log: vec![],
            }
        }
        fn step(&mut self, name: &str) -> Result<(), String> {
            self.log.push(name.into());
            if self.fail == name { Err("test".into()) } else { Ok(()) }
        }
        fn is_as_before(&self) -> bool {
            self.other_running
                && !self.app_running
                && !self.shortcut
                && self.record.is_none()
                && self.run_key == [entry("WacOSLocal", "\"C:\\w\\WacOSShell.exe\"")]
        }
    }

    impl SwitchSteps for Fake {
        fn find_other(&mut self) -> Option<SwitchRecord> {
            Some(SwitchRecord {
                version: SwitchRecord::VERSION,
                shell_path: "C:\\w\\WacOSShell.exe".into(),
                was_running: self.other_running,
                autostart: self.run_key.iter().find(|e| e.name == "WacOSLocal").cloned(),
            })
        }
        fn load_record(&mut self) -> Option<SwitchRecord> {
            self.record.clone()
        }
        fn save_record(&mut self, record: &SwitchRecord) -> Result<(), String> {
            self.step("save")?;
            self.record = Some(record.clone());
            Ok(())
        }
        fn forget_record(&mut self) {
            self.record = None;
        }
        fn ask_other_to_close(&mut self, _: &SwitchRecord) -> Result<(), String> {
            self.step("ask")?;
            self.other_running = !self.closes;
            Ok(())
        }
        fn wait_for_other_to_close(&mut self) -> bool {
            !self.other_running
        }
        fn wait_for_taskbar(&mut self) -> bool {
            self.taskbar_returns
        }
        fn start_app(&mut self) -> Result<(), String> {
            assert!(!self.other_running, "both shells at once");
            self.step("start app")?;
            self.app_running = true;
            Ok(())
        }
        fn stop_app(&mut self) -> Result<(), String> {
            self.step("stop app")?;
            self.app_running = false;
            Ok(())
        }
        fn restore_taskbar(&mut self) -> Result<(), String> {
            self.step("restore")
        }
        fn start_other(&mut self, _: &SwitchRecord) -> Result<(), String> {
            assert!(!self.app_running, "both shells at once");
            self.step("start other")?;
            self.other_running = true;
            Ok(())
        }
        fn write_autostart(&mut self, new: &AutostartEntry) -> Result<(), String> {
            self.step("write autostart")?;
            self.run_key.retain(|e| e.name != new.name);
            self.run_key.push(new.clone());
            Ok(())
        }
        fn remove_autostart(&mut self, name: &str) -> Result<(), String> {
            self.step("remove autostart")?;
            self.run_key.retain(|e| e.name != name);
            Ok(())
        }
        fn own_autostart(&self) -> AutostartEntry {
            entry("Cuttlebar", "\"C:\\t\\cuttlebar.exe\"")
        }
        fn add_undo_shortcut(&mut self) -> Result<(), String> {
            self.step("shortcut")?;
            self.shortcut = true;
            Ok(())
        }
        fn remove_undo_shortcut(&mut self) {
            self.shortcut = false;
        }
    }

    #[test]
    fn switch_keep_undo_ends_where_it_started() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        assert!(fake.app_running && !fake.other_running && fake.shortcut);
        assert_eq!(fake.run_key.len(), 1, "autostart changes only after Keep");
        assert_eq!(fake.run_key[0].name, "WacOSLocal");

        keep(&mut fake).unwrap();
        assert_eq!(fake.run_key.len(), 1, "only one of the two starts at login");
        assert_eq!(fake.run_key[0].name, "Cuttlebar");

        assert_eq!(undo(&mut fake), Ok(vec![]));
        assert!(fake.is_as_before());
    }

    #[test]
    fn undo_without_keep_ends_where_it_started() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        assert_eq!(undo(&mut fake), Ok(vec![]));
        assert!(fake.is_as_before());
    }

    #[test]
    fn if_the_other_shell_stays_open_nothing_changes() {
        let mut fake = Fake::new();
        fake.closes = false;
        assert_eq!(switch(&mut fake), Err(SwitchError::OtherStaysOpen));
        assert!(fake.is_as_before());
        assert!(!fake.log.contains(&"start app".into()));
    }

    #[test]
    fn every_failure_leads_back() {
        for step in ["save", "shortcut", "ask", "start app"] {
            let mut fake = Fake::new();
            fake.fail = step;
            assert!(switch(&mut fake).is_err(), "{step}");
            assert!(fake.is_as_before(), "{step}");
        }
        let mut fake = Fake::new();
        fake.taskbar_returns = false;
        assert_eq!(switch(&mut fake), Err(SwitchError::TaskbarMissing));
        assert!(fake.is_as_before());
    }

    #[test]
    fn a_second_switch_does_not_overwrite_the_record() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        let record = fake.record.clone();
        assert_eq!(switch(&mut fake), Err(SwitchError::AlreadySwitched));
        assert_eq!(fake.record, record);
    }

    #[test]
    fn undo_before_any_switch_changes_nothing() {
        let mut fake = Fake::new();
        assert_eq!(undo(&mut fake), Err(SwitchError::NothingToUndo));
        assert!(fake.is_as_before() && fake.log.is_empty());
    }

    #[test]
    fn undo_works_without_the_record() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        fake.record = None;
        assert_eq!(undo(&mut fake), Ok(vec![]));
        assert!(fake.is_as_before());
    }

    #[test]
    fn undo_goes_on_when_one_step_fails() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        fake.fail = "restore";
        let problems = undo(&mut fake).unwrap();
        assert_eq!(problems.len(), 1);
        assert!(fake.other_running);
    }

    #[test]
    fn the_record_stays_if_the_other_shell_does_not_start() {
        let mut fake = Fake::new();
        switch(&mut fake).unwrap();
        fake.fail = "start other";
        assert_eq!(undo(&mut fake).unwrap().len(), 1);
        assert!(fake.record.is_some() && fake.shortcut, "the user can try again");
    }

    #[test]
    fn no_autostart_before_means_none_after() {
        let mut fake = Fake::new();
        fake.run_key.clear();
        switch(&mut fake).unwrap();
        keep(&mut fake).unwrap();
        assert!(fake.run_key.is_empty());
        undo(&mut fake).unwrap();
        assert!(fake.run_key.is_empty());
    }

    #[test]
    fn record_round_trip_keeps_quotes_and_backslashes() {
        let record = Fake::new().find_other().unwrap();
        assert_eq!(SwitchRecord::from_text(&record.to_text()), Some(record));
        assert_eq!(SwitchRecord::from_text("nonsense"), None);
    }
}
