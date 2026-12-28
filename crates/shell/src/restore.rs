//! `--restore` and `--quit`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bar_core::app::{APP_NAME, EVENT_QUIT};
use bar_core::cli::Mode;
use bar_core::switch::other;
use bar_core::taskbar::{RestorePlan, TaskbarState, restore_plan};
use bar_platform::process::{self, Process};
use bar_platform::sync::{NamedEvent, SingleInstance};
use bar_platform::{crash, log};

use crate::paths::{Paths, forget};
use crate::{Outcome, steps};

/// Waits until no main process is left.
fn wait_until_closed(app: &str, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while SingleInstance::exists_as(app) {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

pub fn quit() -> Outcome {
    if !SingleInstance::exists() {
        return Ok(format!("{APP_NAME} is not running."));
    }
    NamedEvent::signal_existing(EVENT_QUIT);
    if wait_until_closed(APP_NAME, Duration::from_secs(10)) {
        return Ok(format!("{APP_NAME} is closed."));
    }
    Err(format!(
        "{APP_NAME} does not react. Use --restore, which ends it and restores the taskbar."
    ))
}

/// Closes a running copy: first politely, then by force. It is our own program,
/// and it is checked by creation time as well as by number.
pub fn close_running_copy(paths: &Paths) -> Result<(), String> {
    if !SingleInstance::exists_as(paths.name) {
        return Ok(());
    }
    let main = [Mode::Full, Mode::Try]
        .iter()
        .find_map(|mode| Process::open(steps::load_saved(paths, *mode)?.main));
    NamedEvent::signal_existing_as(paths.name, EVENT_QUIT);
    if !wait_until_closed(paths.name, Duration::from_secs(3)) {
        log::write("the running copy does not react and is ended by force");
        main.ok_or("a running copy does not react, and its number is unknown")?.terminate(1)?;
        wait_until_closed(paths.name, Duration::from_secs(3));
    }
    wait_for_guard(paths);
    Ok(())
}

/// The guard may still be restoring the taskbar. Two processes must not do
/// that at the same time as a third one hides it.
pub fn wait_for_guard(paths: &Paths) {
    let Some(note) = paths.read_guard_note() else { return };
    if note.guard == process::current() {
        return;
    }
    if let Some(guard) = Process::open(note.guard)
        && !guard.wait(40_000)
    {
        log::write("the old guard does not end");
    }
}

/// Brings the taskbar back, whoever hid it. Also used by the switch.
pub fn restore_now(paths: &Paths) -> Result<RestorePlan, String> {
    let saved = steps::load_saved(paths, Mode::Full);
    // Without an answer from Explorer, assume the worst: a hidden taskbar.
    let live = steps::read_taskbar().unwrap_or(TaskbarState { visible: false, auto_hide: true });
    let plan = restore_plan(saved.as_ref(), live);
    steps::restore_taskbar(Mode::Full, plan)?;
    forget(&paths.saved_state(Mode::Full));
    steps::disarm_login_restore(paths.name);
    Ok(plan)
}

pub fn command(paths: &Paths, after_login: bool, dry_run: bool) -> Outcome {
    if dry_run {
        return describe(paths);
    }
    paths.start_log("restore");
    crash::install();
    if after_login {
        // The app may have started again at this login, and then it needs its file.
        if SingleInstance::exists() || steps::load_saved(paths, Mode::Full).is_none() {
            return Ok(String::new());
        }
        return finish(restore_now(paths)?);
    }
    // An older version with the former name can have hidden it too.
    let former = paths.former(PathBuf::new());
    for copy in [paths, &former] {
        if let Err(why) = close_running_copy(copy) {
            // Never a reason to leave the taskbar hidden.
            log::write(&why);
        }
    }
    let plan = restore_now(paths)?;
    if former.saved_state(Mode::Full).exists() {
        restore_now(&former)?;
    }
    finish(plan)
}

fn finish(plan: RestorePlan) -> Outcome {
    let mut text = match plan {
        RestorePlan::NOTHING => String::from("The Windows taskbar is visible."),
        _ => String::from("The Windows taskbar is back."),
    };
    if !process::find(other::SHELL_EXE).is_empty() {
        text += &format!(" {} is running and may hide it again.", other::NAME);
    }
    Ok(text)
}

fn describe(paths: &Paths) -> Outcome {
    let live = steps::read_taskbar()?;
    let saved = steps::load_saved(paths, Mode::Full);
    let running = SingleInstance::exists();
    Ok(format!(
        "Running copy to close: {running}\nTaskbar now: {live:?}\nSaved state: {saved:?}\nWould do: {:?}",
        restore_plan(saved.as_ref(), live)
    ))
}
