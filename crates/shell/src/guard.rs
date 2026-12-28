//! The guard: a small second process that outlives the main one.

use std::time::{Duration, Instant};

use bar_core::app::{EVENT_GAME_OFF, EVENT_GAME_ON, EVENT_GUARD_READY, EVENT_KEEP, EVENT_UNDO};
use bar_core::cli::{GuardArgs, Mode};
use bar_core::guard::{AfterMain, GuardNote, ProcessIdentity, after_main_ended, is_tied};
use bar_core::switch::TRIAL_SECONDS;
use bar_core::taskbar::{TaskbarState, restore_plan};
use bar_platform::hotkey::{self, UndoKey, Wake};
use bar_platform::process::{self, Job, Process};
use bar_platform::sync::NamedEvent;
use bar_platform::{crash, log};

use crate::paths::{Paths, forget};
use crate::{Outcome, steps, switching};

const READY_LIMIT_MS: u32 = 5_000;

fn ready_event(main: ProcessIdentity) -> String {
    format!("{EVENT_GUARD_READY}.{}", main.pid)
}

fn strings(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Called by the main process. Returns once the guard is watching.
///
/// The guard is started through a launcher that exits right away. "End process
/// tree" follows the chain of parents, and the guard's parent is then gone.
pub fn start(
    paths: &Paths,
    mode: Mode,
    main: ProcessIdentity,
    trial: bool,
) -> Result<GuardNote, String> {
    forget(&paths.guard_note());
    // A new event each time, because it stays set once it has been set.
    let ready = NamedEvent::create(&ready_event(main))?;
    let args = GuardArgs { main, mode, trial }.to_args("--launch-guard");
    process::start(&paths.program, &paths.arguments(&strings(&args)), Job::Leave)?;
    if !ready.wait(READY_LIMIT_MS) {
        return Err("the guard did not get ready in time".into());
    }
    paths.read_guard_note().ok_or("the guard's note is missing".into())
}

/// The launcher.
pub fn launch(paths: &Paths, args: &GuardArgs) -> Outcome {
    paths.start_log("launcher");
    let args = args.to_args("--guard");
    process::start(&paths.program, &paths.arguments(&strings(&args)), Job::Leave)?;
    Ok(String::new())
}

/// The guard itself.
pub fn run(paths: &Paths, args: &GuardArgs) -> Outcome {
    paths.start_log("guard");
    crash::install();

    let Some(main) = Process::open(args.main) else {
        // It ended before we could look, so its exit code is unknown.
        return finish(paths, args.mode, u32::MAX);
    };
    // Created before "ready", so the main process always finds them.
    let undo = NamedEvent::create(EVENT_UNDO)?;
    let keep = NamedEvent::create(EVENT_KEEP)?;
    let can_undo = args.mode == Mode::Full && switching::is_switched(paths);
    let wants_key = can_undo && paths.settings().undo_key;
    let take_key = || {
        let key = wants_key.then(UndoKey::register);
        if let Some(Err(why)) = &key {
            log::write(why);
        }
        key
    };
    let mut key = take_key();
    let (game_on, game_off) =
        (NamedEvent::create(EVENT_GAME_ON)?, NamedEvent::create(EVENT_GAME_OFF)?);
    let mut playing = false;

    let job = process::current_job();
    let note = GuardNote { guard: process::current(), tied: is_tied(job) };
    paths.write_guard_note(&note)?;
    NamedEvent::signal_existing(&ready_event(args.main));
    log::write(&format!(
        "watching {} ({:?}, tied={}, job: {job:?})",
        args.main, args.mode, note.tied
    ));

    // One second more than the main process shows, so its own countdown wins.
    let seconds = u64::from(TRIAL_SECONDS) + 1;
    let mut deadline =
        (args.trial && can_undo).then(|| Instant::now() + Duration::from_secs(seconds));
    loop {
        let left = deadline.map_or(u32::MAX, |end| {
            end.saturating_duration_since(Instant::now()).as_millis() as u32
        });
        // Once "Keep" is set it stays set, so it is only waited for before that.
        let game = if playing { &game_off } else { &game_on };
        let mut objects = vec![main.handle(), undo.handle(), game.handle()];
        if deadline.is_some() {
            objects.push(keep.handle());
        }
        let wake = hotkey::wait(&objects, left).unwrap_or_else(|why| {
            // Whatever goes wrong here, the main job stays the same.
            log::write(&why);
            main.wait(u32::MAX);
            Wake::Object(0)
        });
        match wake {
            Wake::Object(0) => return finish(paths, args.mode, main.exit_code()),
            Wake::Object(2) => {
                playing = !playing;
                log::write(if playing { "a game runs" } else { "the game ended" });
                // The old key goes first, or taking it again would fail.
                drop(key.take());
                if !playing {
                    key = take_key();
                }
            }
            Wake::Object(3) => {
                log::write("the user keeps the app");
                deadline = None;
            }
            reason if can_undo => {
                log::write(&format!("going back: {reason:?}"));
                drop(key); // Free it for the next guard.
                let outcome = switching::undo_from_guard(paths, args.main);
                forget(&paths.guard_note());
                return outcome;
            }
            reason => {
                log::write(&format!("ignored without a switch: {reason:?}"));
                if undo.wait(0) {
                    // Nothing to go back to. Keep watching only the main process.
                    main.wait(u32::MAX);
                    return finish(paths, args.mode, main.exit_code());
                }
            }
        }
    }
}

fn finish(paths: &Paths, mode: Mode, exit_code: u32) -> Outcome {
    let state_file = paths.saved_state(mode);
    let decision = after_main_ended(mode, exit_code, state_file.exists());
    log::write(&format!("the main process ended with code {exit_code:#x}: {decision:?}"));
    if decision != AfterMain::Nothing {
        let saved = steps::load_saved(paths, mode);
        // If Explorer doesn't answer, assume the worst.
        let live =
            steps::read_taskbar().unwrap_or(TaskbarState { visible: false, auto_hide: true });
        steps::restore_taskbar(mode, restore_plan(saved.as_ref(), live))?;
        forget(&state_file);
        if decision == AfterMain::Restore {
            steps::disarm_login_restore(paths.name);
            log::write("the taskbar is back");
        }
    }
    forget(&paths.guard_note());
    Ok(String::new())
}
