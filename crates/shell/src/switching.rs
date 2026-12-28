//! Carries out the steps of `bar_core::switch` on this PC, or only prints them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bar_core::app::{APP_NAME, EVENT_QUIT, EVENT_UP};
use bar_core::cli::{Mode, RunOptions};
use bar_core::guard::ProcessIdentity;
use bar_core::switch::{
    self, AutostartEntry, CLOSE_TIMEOUT_MS, SwitchRecord, SwitchSteps, TRIAL_SECONDS, other,
};
use bar_platform::autostart::{self, RunKey};
use bar_platform::process::{self, Job, Process};
use bar_platform::sync::{NamedEvent, SingleInstance};
use bar_platform::{crash, files, log, shortcut};

use crate::paths::{Paths, forget};
use crate::{Outcome, former, main_process, restore, steps};

struct Real<'a> {
    paths: &'a Paths,
    /// Set when this runs inside the guard, which must not wait for itself.
    main_of_guard: Option<ProcessIdentity>,
}

/// Asks again and again until it is true or the time is over.
fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn is_running(exe_name: &str) -> bool {
    !process::find(exe_name).is_empty()
}

/// The program in a login entry: the quoted part, or everything.
fn program_of(entry: &AutostartEntry) -> PathBuf {
    let value = entry.value.trim();
    PathBuf::from(match value.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => value,
    })
}

fn undo_shortcut() -> Result<PathBuf, String> {
    Ok(shortcut::desktop()?.join(format!("Go back to {}.lnk", other::NAME)))
}

impl Real<'_> {
    /// Starts the program and waits until its bar is on the screen.
    fn start_and_wait(&self, args: &[&str], limit: Duration) -> Result<(), String> {
        let up = NamedEvent::create_as(self.paths.name, EVENT_UP)?;
        let args = self.paths.arguments(args);
        let app = process::start(&self.paths.program, &args, Job::Leave)?;
        let mut ended = false;
        wait_until(limit, || {
            ended = app.wait(0);
            ended || up.wait(0)
        });
        // `--start` may have started another process for the bar and ended well.
        match (up.wait(0), ended && app.exit_code() != 0) {
            (true, false) => Ok(()),
            (_, true) => Err(format!("it ended with code {:#x}, see the log", app.exit_code())),
            _ => Err(format!("its bar did not come up in {} seconds", limit.as_secs())),
        }
    }
}

impl SwitchSteps for Real<'_> {
    fn find_other(&mut self) -> Option<SwitchRecord> {
        let autostart =
            autostart::read(RunKey::EveryLogin, other::AUTOSTART_NAME).unwrap_or_else(|why| {
                log::write(&why);
                None
            });
        let running = process::find(other::SHELL_EXE).into_iter().next().map(|(_, path)| path);
        let was_running = running.is_some();
        let path = running.or_else(|| autostart.as_ref().map(program_of))?;
        path.is_file().then(|| SwitchRecord {
            version: SwitchRecord::VERSION,
            shell_path: path.to_string_lossy().into_owned(),
            was_running,
            autostart,
        })
    }

    fn load_record(&mut self) -> Option<SwitchRecord> {
        SwitchRecord::from_text(&fs::read_to_string(self.paths.switch_record()).ok()?)
    }

    fn save_record(&mut self, record: &SwitchRecord) -> Result<(), String> {
        files::write_safely(&self.paths.switch_record(), &record.to_text())
    }

    fn forget_record(&mut self) {
        forget(&self.paths.switch_record());
    }

    fn ask_other_to_close(&mut self, record: &SwitchRecord) -> Result<(), String> {
        let toggle = Path::new(&record.shell_path).with_file_name(other::TOGGLE_EXE);
        if !toggle.is_file() {
            return Err(format!("{} is missing", toggle.display()));
        }
        // The program is a toggle: with the shell already closed it would start it.
        if is_running(other::SHELL_EXE) {
            process::start::<&str>(&toggle, &[], Job::Leave)?;
        }
        Ok(())
    }

    fn wait_for_other_to_close(&mut self) -> bool {
        let limit = Duration::from_millis(CLOSE_TIMEOUT_MS.into());
        if !wait_until(limit, || !is_running(other::SHELL_EXE)) {
            return false;
        }
        // Its watcher may still be working on the taskbar.
        if !wait_until(Duration::from_secs(5), || !is_running(other::WATCHER_EXE)) {
            log::write(&format!("{} keeps running", other::WATCHER_EXE));
        }
        true
    }

    fn wait_for_taskbar(&mut self) -> bool {
        wait_until(Duration::from_secs(10), || steps::read_taskbar().is_ok_and(|s| s.visible))
    }

    fn start_app(&mut self) -> Result<(), String> {
        self.start_and_wait(&["--i-am-supervised", "--trial"], Duration::from_secs(15))
    }

    fn stop_app(&mut self) -> Result<(), String> {
        let Some(main) = self.main_of_guard else {
            return restore::close_running_copy(self.paths);
        };
        let Some(main) = Process::open(main) else { return Ok(()) };
        NamedEvent::signal_existing(EVENT_QUIT);
        if !main.wait(3_000) {
            log::write("the main process does not react and is ended by force");
            main.terminate(1)?;
            main.wait(3_000);
        }
        Ok(())
    }

    fn restore_taskbar(&mut self) -> Result<(), String> {
        restore::restore_now(self.paths).map(|_| ())
    }

    fn start_other(&mut self, record: &SwitchRecord) -> Result<(), String> {
        if !is_running(other::SHELL_EXE) {
            process::start::<&str>(Path::new(&record.shell_path), &[], Job::Leave)?;
        }
        match wait_until(Duration::from_secs(5), || is_running(other::SHELL_EXE)) {
            true => Ok(()),
            false => Err(format!("{} did not stay open", other::NAME)),
        }
    }

    fn write_autostart(&mut self, entry: &AutostartEntry) -> Result<(), String> {
        autostart::write(RunKey::EveryLogin, entry)
    }

    fn remove_autostart(&mut self, name: &str) -> Result<(), String> {
        autostart::remove(RunKey::EveryLogin, name)
    }

    fn own_autostart(&self) -> AutostartEntry {
        self.paths.login_entry(self.paths.name, &["--i-am-supervised"])
    }

    fn add_undo_shortcut(&mut self) -> Result<(), String> {
        let args = bar_core::cli::join_arguments(&self.paths.arguments(&["--undo"]));
        let description = format!("Closes {} and starts {}", self.paths.name, other::NAME);
        shortcut::create(&undo_shortcut()?, &self.paths.program, &args, &description)
    }

    fn remove_undo_shortcut(&mut self) {
        if let Ok(file) = undo_shortcut() {
            forget(&file);
        }
    }
}

/// Reads the real PC, but only prints what would be changed.
struct DryRun<'a> {
    real: Real<'a>,
    record: Option<SwitchRecord>,
    lines: Vec<String>,
}

impl<'a> DryRun<'a> {
    fn new(paths: &'a Paths) -> Self {
        let mut real = Real { paths, main_of_guard: None };
        let record = real.load_record();
        Self { real, record, lines: vec![] }
    }

    fn say(&mut self, line: String) {
        self.lines.push(format!("{}. {line}", self.lines.len() + 1));
    }

    fn outcome<T, E: ToString>(self, result: Result<T, E>) -> Outcome {
        let mut text = String::from("Dry run, nothing was changed.\n") + &self.lines.join("\n");
        if let Err(why) = result {
            text += &format!("\nIt would stop here: {}", why.to_string());
        }
        Ok(text)
    }
}

impl SwitchSteps for DryRun<'_> {
    fn find_other(&mut self) -> Option<SwitchRecord> {
        let found = self.real.find_other()?;
        self.say(format!("Found {} (running: {})", found.shell_path, found.was_running));
        Some(found)
    }
    fn load_record(&mut self) -> Option<SwitchRecord> {
        self.record.clone()
    }
    fn save_record(&mut self, _: &SwitchRecord) -> Result<(), String> {
        let file = self.real.paths.switch_record();
        self.say(format!("Would write down how it was set up in {}", file.display()));
        Ok(())
    }
    fn forget_record(&mut self) {
        self.say("Would delete the record of the switch".into());
    }
    fn ask_other_to_close(&mut self, record: &SwitchRecord) -> Result<(), String> {
        let toggle = Path::new(&record.shell_path).with_file_name(other::TOGGLE_EXE);
        if !toggle.is_file() {
            return Err(format!("{} is missing", toggle.display()));
        }
        self.say(format!("Would ask {} to close with {}", other::NAME, toggle.display()));
        Ok(())
    }
    fn wait_for_other_to_close(&mut self) -> bool {
        self.say(format!("Would wait up to {} seconds until it ends", CLOSE_TIMEOUT_MS / 1000));
        true
    }
    fn wait_for_taskbar(&mut self) -> bool {
        self.say("Would wait until the Windows taskbar is visible".into());
        true
    }
    fn start_app(&mut self) -> Result<(), String> {
        self.say(format!("Would start {APP_NAME} and ask \"Keep?\" for {TRIAL_SECONDS} seconds"));
        Ok(())
    }
    fn stop_app(&mut self) -> Result<(), String> {
        self.say(format!("Would close {APP_NAME} and its guard"));
        Ok(())
    }
    fn restore_taskbar(&mut self) -> Result<(), String> {
        self.say("Would bring the Windows taskbar back".into());
        Ok(())
    }
    fn start_other(&mut self, record: &SwitchRecord) -> Result<(), String> {
        self.say(format!("Would start {}", record.shell_path));
        Ok(())
    }
    fn write_autostart(&mut self, entry: &AutostartEntry) -> Result<(), String> {
        self.say(format!("Would start at login: {} = {}", entry.name, entry.value));
        Ok(())
    }
    fn remove_autostart(&mut self, name: &str) -> Result<(), String> {
        self.say(format!("Would no longer start at login: {name}"));
        Ok(())
    }
    fn own_autostart(&self) -> AutostartEntry {
        self.real.own_autostart()
    }
    fn add_undo_shortcut(&mut self) -> Result<(), String> {
        let file = undo_shortcut()?;
        self.say(format!("Would add the undo shortcut {}", file.display()));
        Ok(())
    }
    fn remove_undo_shortcut(&mut self) {
        self.say("Would remove the undo shortcut".into());
    }
}

/// Has the user switched, so that there is something to go back to?
pub fn is_switched(paths: &Paths) -> bool {
    Real { paths, main_of_guard: None }.load_record().is_some()
}

pub fn switch(paths: &Paths, supervised: bool, dry_run: bool) -> Outcome {
    if dry_run {
        let mut dry = DryRun::new(paths);
        let result = switch::switch(&mut dry);
        if result.is_ok() {
            dry.say(format!("If you click Keep: {APP_NAME} starts at login instead"));
        }
        return dry.outcome(result);
    }
    if !supervised {
        return Err("This hides the Windows taskbar, so it also needs --i-am-supervised.\n\
             Use --switch --dry-run to see what it would do."
            .into());
    }
    if SingleInstance::exists() {
        return Err(format!("{APP_NAME} is already running. Close it with --quit first."));
    }
    paths.start_log("switch");
    crash::install();
    switch::switch(&mut Real { paths, main_of_guard: None }).map_err(|e| e.to_string())?;
    Ok(format!("{APP_NAME} is running. Click Keep within {TRIAL_SECONDS} seconds to stay."))
}

/// The first time this is a switch, with its question and its way back. Later
/// the other shell is already closed, and the app only has to start.
pub fn start(paths: &Paths, supervised: bool) -> Outcome {
    former::bring_leftovers(paths)?;
    let mut real = Real { paths, main_of_guard: None };
    if real.load_record().is_none() && real.find_other().is_some() {
        return switch(paths, supervised, false);
    }
    let options = RunOptions { supervised, ..Default::default() };
    main_process::run(paths, Mode::Full, &options)
}

/// For the setup: starts the installed program, and lets it start at login.
pub fn start_installed(paths: &Paths) -> Result<(), String> {
    let mut real = Real { paths, main_of_guard: None };
    // With another shell on this PC, the first start asks "Keep?" and writes the
    // login entry itself.
    let is_switch = real.load_record().is_none() && real.find_other().is_some();
    // Closing the other shell takes a while too.
    real.start_and_wait(&["--start", "--i-am-supervised"], Duration::from_secs(60))?;
    if !is_switch && is_free(real.find_other().as_ref()) {
        let entry = real.own_autostart();
        real.write_autostart(&entry)?;
    }
    Ok(())
}

/// May this app start at login? Not beside the other shell. A record of the
/// switch says nothing about it: a virus scanner can delete the entry later.
fn is_free(other: Option<&SwitchRecord>) -> bool {
    other.is_none_or(|other| other.autostart.is_none())
}

/// For updates: starts the bar, and it has to stay for a while.
pub fn start_and_stay(paths: &Paths, args: &[&str], stay: Duration) -> Result<(), String> {
    Real { paths, main_of_guard: None }.start_and_wait(args, Duration::from_secs(30))?;
    match wait_until(stay, || !SingleInstance::exists_as(paths.name)) {
        true => Err("its bar ended right after the start".into()),
        false => Ok(()),
    }
}

/// After the program has moved, everything that points to it is written again.
pub fn follow(paths: &Paths) -> Result<(), String> {
    let mut real = Real { paths, main_of_guard: None };
    if autostart::read(RunKey::EveryLogin, paths.name)?.is_some() {
        let entry = real.own_autostart();
        real.write_autostart(&entry)?;
    }
    if undo_shortcut()?.exists() {
        real.add_undo_shortcut()?;
    }
    Ok(())
}

pub fn undo(paths: &Paths, dry_run: bool) -> Outcome {
    if dry_run {
        let mut dry = DryRun::new(paths);
        if dry.record.is_none() {
            dry.record = dry.find_other();
            dry.say("No switch has happened yet. This is what an undo would do:".into());
        }
        let result = switch::undo(&mut dry);
        return dry.outcome(result);
    }
    paths.start_log("undo");
    crash::install();
    finish_undo(switch::undo(&mut Real { paths, main_of_guard: None }))
}

/// The guard does the undo itself when the button, the key or the countdown asks for it.
pub fn undo_from_guard(paths: &Paths, main: ProcessIdentity) -> Outcome {
    finish_undo(switch::undo(&mut Real { paths, main_of_guard: Some(main) }))
}

fn finish_undo(result: Result<Vec<String>, switch::SwitchError>) -> Outcome {
    let problems = result.map_err(|e| e.to_string())?;
    if problems.is_empty() {
        log::write("the undo is complete");
        return Ok(format!("{} is back.", other::NAME));
    }
    Err(format!("The undo had problems:\n{}", problems.join("\n")))
}

pub fn keep(paths: &Paths) -> Result<(), String> {
    switch::keep(&mut Real { paths, main_of_guard: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_shell_starts_at_login() {
        let entry = AutostartEntry { name: "Shell".into(), value: "a.exe".into(), expand: false };
        let other = |autostart| SwitchRecord {
            version: SwitchRecord::VERSION,
            shell_path: "a.exe".into(),
            was_running: false,
            autostart,
        };
        assert!(is_free(None));
        assert!(is_free(Some(&other(None))));
        assert!(!is_free(Some(&other(Some(entry)))));
    }

    #[test]
    fn finds_the_program_in_a_login_entry() {
        let of = |value: &str| {
            program_of(&AutostartEntry { name: "x".into(), value: value.into(), expand: false })
        };
        assert_eq!(of(r#""C:\a b\x.exe" --y"#), Path::new(r"C:\a b\x.exe"));
        assert_eq!(of(r"C:\a b\x.exe"), Path::new(r"C:\a b\x.exe"));
    }
}
