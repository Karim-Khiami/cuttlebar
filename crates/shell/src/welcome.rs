//! What a double click on the program does: it asks, and then installs, updates
//! or only shows the bar. Nothing is hidden before somebody has said yes.

use std::path::Path;

use bar_core::app::{APP_NAME, FORMER_NAME};
use bar_core::cli::{Mode, RunOptions};
use bar_platform::console::{self, Answer};
use bar_platform::log;
use bar_platform::sync::SingleInstance;

use crate::former::{self, Former};
use crate::paths::Paths;
use crate::{Outcome, install, main_process, restore, switching};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const BACK: &str = "You can go back at any time: right-click the clock and choose Quit, or open \
                    \"Restore the Windows taskbar\" in Start. To remove it, use Settings > Apps.";

/// What there is to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    /// It isn't on this PC yet.
    Install,
    /// Only a version with the former name is.
    Move,
    /// Another file of it is.
    Update,
    /// This is the installed file.
    Start,
    /// This is the installed file, and it already runs.
    Nothing,
}

impl Question {
    fn of(installed: bool, is_this: bool, running: bool, former: bool) -> Self {
        match (installed, is_this) {
            (false, _) if former => Self::Move,
            (false, _) => Self::Install,
            (true, false) => Self::Update,
            (true, true) if running => Self::Nothing,
            (true, true) => Self::Start,
        }
    }

    fn text(self) -> String {
        match self {
            Self::Install => format!(
                "Do you want to put {APP_NAME} {VERSION} on this PC?\n\n\
                 Yes: it is installed for you only and takes the place of the Windows taskbar. \
                 It also starts when you sign in. It asks GitHub for new versions and tells you \
                 about them, and the settings have a switch for that.\n\n\
                 No: it only shows itself beside your normal taskbar, so you can have a look.\n\n\
                 {BACK}"
            ),
            Self::Move => format!(
                "{FORMER_NAME} is called {APP_NAME} now. Do you want to replace it with this \
                 file, version {VERSION}?\n\n\
                 The bar is gone for a few seconds. Your settings and pins come along, and the \
                 old program is removed. From now on it asks GitHub for new versions and tells \
                 you about them. The settings have a switch for that."
            ),
            Self::Update => format!(
                "{APP_NAME} is already on this PC. Do you want to replace it with this file, \
                 version {VERSION}?\n\n\
                 The bar is gone for about two seconds. Your settings and pins stay. From now on \
                 it asks GitHub for new versions and tells you about them. The settings have a \
                 switch for that."
            ),
            Self::Start => format!(
                "Do you want to start {APP_NAME}? It takes the place of the Windows taskbar.\n\n\
                 {BACK}"
            ),
            Self::Nothing => format!("{APP_NAME} is already running."),
        }
    }
}

pub fn show(paths: &Paths) -> Outcome {
    let program = install::installed_program()?;
    let is_this = install::is_same(&paths.program, &program);
    let former = Former::installed(paths)?.is_some();
    let question = Question::of(program.is_file(), is_this, SingleInstance::exists(), former);
    let text = question.text();
    match question {
        Question::Nothing => return Err(text),
        Question::Install => match console::ask(&text, true) {
            Answer::Yes => {}
            Answer::No => return main_process::run(paths, Mode::Try, &RunOptions::default()),
            Answer::Cancel => return Ok(String::new()),
        },
        Question::Move | Question::Update | Question::Start => {
            if console::ask(&text, false) != Answer::Yes {
                return Ok(String::new());
            }
        }
    }
    set_up(paths, true, false)
}

/// Installs this file, or updates the installed one, and starts it.
pub fn set_up(paths: &Paths, supervised: bool, dry_run: bool) -> Outcome {
    if !paths.is_default() {
        // The program and its shortcuts have only one place.
        return Err("--setup doesn't work with --data-dir.".into());
    }
    if dry_run {
        let first = install::install(paths, true)?;
        let running = SingleInstance::exists();
        let close = if running { "The running copy would be closed first. " } else { "" };
        let mut former = String::new();
        if let Some(folder) = former::leftovers(paths) {
            former += &format!("\nThe settings would come along from {}.", folder.display());
        }
        if let Some(old) = Former::installed(paths)? {
            former += &format!("\n{} would be removed.", old.paths.program.display());
        }
        return Ok(format!(
            "{first}\n{close}Then the new one would start, now and at every login.{former}"
        ));
    }
    if !supervised {
        return Err("This hides the Windows taskbar, so it also needs --i-am-supervised.".into());
    }
    paths.start_log("setup");
    // Its guard has to be gone too, because Windows doesn't replace a file that runs.
    restore::close_running_copy(paths)?;
    let program = install::installed_program()?;
    let begin = || {
        if !install::is_same(&paths.program, &program) {
            install::install(paths, false)?;
        }
        start(paths, &program)
    };
    match Former::installed(paths)? {
        Some(old) => old.replace(paths, begin)?,
        None => {
            former::bring_leftovers(paths)?;
            begin()?;
        }
    }
    Ok(format!("{APP_NAME} {VERSION} is installed and running."))
}

fn start(paths: &Paths, program: &Path) -> Result<(), String> {
    let mut installed = paths.clone();
    installed.program = program.into();
    switching::start_installed(&installed)?;
    log::write("set up");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_situation_has_its_question() {
        assert_eq!(Question::of(false, false, false, false), Question::Install);
        // Somebody only looked at it with --try before.
        assert_eq!(Question::of(false, false, true, false), Question::Install);
        assert_eq!(Question::of(true, false, true, false), Question::Update);
        assert_eq!(Question::of(true, false, false, false), Question::Update);
        assert_eq!(Question::of(true, true, false, false), Question::Start);
        assert_eq!(Question::of(true, true, true, false), Question::Nothing);
        assert_eq!(Question::of(false, false, false, true), Question::Move);
        assert_eq!(Question::of(true, false, false, true), Question::Update);
        for question in [Question::Install, Question::Start] {
            assert!(question.text().contains("takes the place of the Windows taskbar"));
            assert!(question.text().contains("go back at any time"));
        }
        // Nothing goes online before somebody has read about it and said yes.
        for question in [Question::Install, Question::Move, Question::Update] {
            assert!(question.text().contains("asks GitHub"));
        }
    }
}
