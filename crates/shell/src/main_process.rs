//! The main process: owns the windows and carries out the commands of `State`.

use std::collections::VecDeque;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use bar_core::app::{
    APP_NAME, EVENT_GAME_OFF, EVENT_GAME_ON, EVENT_KEEP, EVENT_QUIT, EVENT_UNDO, EVENT_UP,
    FORMER_NAME,
};
use bar_core::apps::pins_to_text;
use bar_core::cli::{Fault, Mode, RunOptions};
use bar_core::guard::GuardNote;
use bar_core::keyboard::Taken;
use bar_core::layout::to_pixels;
use bar_core::safety::{self, SafetySteps};
use bar_core::state::{Command, Event, Request, Screen, Setup, State};
use bar_core::update::Found;
use bar_platform::appbar::{Reservation, Side, Wish};
use bar_platform::audio::{self, Audio};
use bar_platform::clips::Listener;
use bar_platform::hook::Hook;
use bar_platform::keys::Keys;
use bar_platform::media::Media;
use bar_platform::process::{self, Process};
use bar_platform::sync::{NamedEvent, SingleInstance};
use bar_platform::system::{self, System};
use bar_platform::window::{self, Notifier, Window};
use bar_platform::work::Workers;
use bar_platform::{
    awake, crash, drop, files, log, look, monitor, open_windows, overlay, session, taskbar,
};
use bar_ui::Fonts;

use crate::live::Live;
use crate::paths::Paths;
use crate::steps::Steps;
use crate::{Outcome, former, restore, switching, update};

/// Windows can drop a hook without a word, so an old one gets replaced.
const HOOK_AGE: Duration = Duration::from_secs(60);

/// What somebody reads who starts it in a terminal without a command.
fn how_to_start() -> String {
    format!(
        "{APP_NAME} takes the place of the Windows taskbar, so it needs to be asked for.\n\n\
         A double click on the file asks what you want. In a terminal, --install puts it into \
         your Start menu, and --try only shows it beside the normal taskbar."
    )
}

pub fn run(paths: &Paths, mode: Mode, options: &RunOptions) -> Outcome {
    if mode == Mode::Full && !options.supervised {
        return Err(how_to_start());
    }
    let running = || format!("{APP_NAME} is already running. Close it with --quit.");
    let _instance = SingleInstance::acquire()?.ok_or_else(running)?;
    // Two copies with different data folders may run side by side, but only one
    // of them can own the taskbar.
    let _taskbar = match mode {
        Mode::Full => Some(SingleInstance::acquire_taskbar()?.ok_or_else(running)?),
        Mode::Try => None,
    };
    if mode == Mode::Full && SingleInstance::has_taskbar(FORMER_NAME) {
        return Err(format!(
            "{FORMER_NAME} is running, and only one of them can have the taskbar. A double click \
             on the file of {APP_NAME} replaces it."
        ));
    }
    let outcome = run_alone(paths, mode, options);
    if let Err(why) = &outcome
        && paths.saved_state(mode).exists()
    {
        // The taskbar may still be hidden. The guard restores it as soon as this
        // process is gone, so end now, without a message box in the way.
        log::write(&format!("the guard has to restore: {why}"));
        process::end_current(1);
    }
    outcome
}

fn run_alone(paths: &Paths, mode: Mode, options: &RunOptions) -> Outcome {
    paths.start_log("main");
    crash::install();
    log::write(&format!("starting ({mode:?})"));

    let quit = NamedEvent::create(EVENT_QUIT)?;
    // Held open here, so they keep their value when a guard has to be replaced.
    let undo = NamedEvent::create(EVENT_UNDO)?;
    let keep = NamedEvent::create(EVENT_KEEP)?;
    restore::wait_for_guard(paths);

    // Held open here for the guard, which waits for one of them.
    let game_on = NamedEvent::create(EVENT_GAME_ON)?;
    let game_off = NamedEvent::create(EVENT_GAME_OFF)?;

    report(former::bring_leftovers(paths));
    let can_undo = mode == Mode::Full && switching::is_switched(paths);
    let trial = options.trial && can_undo;
    if !paths.settings_file().exists() {
        let settings = paths.settings().to_text();
        report(files::write_safely(&paths.settings_file(), &settings));
    }

    let pins = paths.pins();
    if mode == Mode::Full && !paths.pins_file().exists() {
        // From now on they are the user's own, whatever happens in Windows.
        report(files::write_safely(&paths.pins_file(), &pins_to_text(&pins)));
    }

    // The windows come first: if they fail, the taskbar was never touched.
    let window = Window::create()?;
    let fonts = Rc::new(Fonts::new().map_err(|e| format!("fonts: {e}"))?);
    let screens = read_screens(mode, None);
    let settings = paths.settings();
    let mut taken = settings.taken_keys();
    let mut live = Live::new(fonts.clone(), &screens)?;
    let (mut state, first) = State::new(Setup {
        mode,
        trial,
        can_undo,
        settings,
        pins,
        usage: paths.usage(),
        note: paths.note(),
        look: look::effects(),
        clock: look::clock(),
        battery: system::battery(),
        screens,
        updates: update::source(paths, mode, options.feed.as_deref()),
        measure: fonts,
    });

    let main = process::current();
    let mut steps = Steps { paths, mode, main, trial };
    for note in safety::enter(&mut steps, mode, main).map_err(|refusal| refusal.to_string())? {
        log::write(&format!("full mode would refuse: {note}"));
        println!("Full mode would refuse to start: {note}");
    }
    // From here on every way out passes `safety::leave`, or ends the process
    // so that the guard restores.
    let mut watch = start_watch(mode);
    watch_guard(paths, window.notifier());
    watch_quit(quit, window.notifier());
    let session_paths = paths.clone();
    window::on_session_end(move || {
        log::write("the user signs out");
        let mut steps = Steps { paths: &session_paths, mode, main, trial: false };
        report(safety::leave(&mut steps));
    });
    let space = reserve_space(mode, room(&state), &window.notifier());

    // The first picture comes before the threads, because each of them loads a
    // part of Windows, and only one can load at a time.
    live.redraw(&state);
    let workers = Workers::start(window.notifier());
    let (media, sound) = (Media::start(window.notifier()), Audio::start(window.notifier()));
    let system = System::start(window.notifier());
    look::read(window.notifier());
    let started = Instant::now();
    let mut keys = Keys::create()?;
    let mut hook = start_hook(mode, taken, &state, &window.notifier());
    let mut renewed = Instant::now();
    let mut guard_restarts = 0;
    let mut gave_up = None;
    let mut playing = false;
    let mut listener = None;
    let mut carry_out = |command: Command, state: &State, next: &mut VecDeque<Event>| -> bool {
        match command {
            Command::Redraw => live.redraw(state),
            Command::ReadScreens => {
                let screens = read_screens(mode, space.as_ref());
                if let Some(space) = &space {
                    space.wish(wishes(&screens, room(state)));
                }
                match live.set_screens(&screens) {
                    Ok(()) => next.push_back(Event::Screens(screens)),
                    Err(why) => log::write(&format!("monitors: {why}")),
                }
            }
            Command::ReadLook => look::read(window.notifier()),
            Command::ReadWindows => open_windows::read_again(),
            Command::Tick(on) => window.tick(on),
            Command::Beat(on) => window.beat(on),
            Command::Hop(id) if state.animations() => live.hop(id),
            Command::Hop(_) => {}
            Command::WatchClicks(on) => report(window.watch_clicks(on)),
            Command::Ask(request) => workers.ask(request),
            Command::Image { id, picture, replaces } => live.set_image(id, picture, replaces),
            Command::Forget(id) => live.forget(id),
            Command::Media(request) => media.ask(request),
            Command::Sound(request) => sound.ask(request),
            Command::System(request) => system.ask(request),
            Command::Chime => audio::chime(),
            Command::Keys(true) => {
                let (x, y) = state.typing_place();
                keys.open(x, y);
            }
            Command::Keys(false) => {
                keys.close();
                if let Some(hook) = &hook {
                    hook.start_is_ready();
                }
            }
            Command::Wait(milliseconds) => window.wait(milliseconds),
            Command::HandOver(window) => keys.hand_over(window),
            Command::ListClosed => {
                if let Some(hook) = &hook {
                    hook.list_is_closed();
                }
            }
            Command::HookReady => {
                if let Some(hook) = &hook {
                    hook.start_is_ready();
                }
            }
            Command::Copy(text) => report(window.copy(&text)),
            Command::Beam(on) => overlay::beam(on),
            Command::Catches(on) => drop::catches(on),
            Command::KeepAwake(on) => report(awake::keep(on)),
            Command::SaveUsage(text) => report(files::write_safely(&paths.usage_file(), &text)),
            Command::Session(session) => {
                log::write(&format!("asked for: {}", session.name()));
                report(session::carry_out(session, window.handle()));
            }
            Command::Above(above) => {
                if let Some(hook) = &hook {
                    hook.above(above);
                }
            }
            Command::RenewHook => {
                if let Some(hook) = hook.as_ref().filter(|_| renewed.elapsed() > HOOK_AGE) {
                    hook.renew();
                    renewed = Instant::now();
                }
            }
            Command::SavePins(pins) => {
                report(files::write_safely(&paths.pins_file(), &pins_to_text(&pins)));
            }
            Command::OpenLicences => {
                let file = paths.licences_file();
                report(files::write_safely(&file, crate::LICENCES));
                workers.ask(Request::Edit(file.to_string_lossy().into_owned()));
            }
            Command::OpenSettings => {
                let file = paths.settings_file().to_string_lossy().into_owned();
                workers.ask(Request::Edit(file));
            }
            Command::Playing(on) => {
                playing = on;
                log::write(if on { "a full-screen game runs" } else { "the game ended" });
                let (new, old) = if on { (&game_on, &game_off) } else { (&game_off, &game_on) };
                report(old.reset());
                report(new.set());
                // Rule 8: during a game there is no hook at all.
                hook = None;
                if !on {
                    hook = start_hook(mode, taken, state, &window.notifier());
                }
            }
            Command::TakeKeys(keys) => {
                taken = keys;
                // The old one goes first, so there are never two.
                hook = None;
                if !playing {
                    hook = start_hook(mode, taken, state, &window.notifier());
                }
            }
            Command::ReadSettings => {
                next.push_back(Event::Settings(Box::new(paths.settings())));
            }
            Command::SaveSettings(text) => {
                report(files::write_safely(&paths.settings_file(), &text));
            }
            Command::SaveNote(text) => report(files::write_safely(&paths.note_file(), &text)),
            Command::Places(places) => open_windows::set_places(places),
            Command::LayDesk(desktop) => live.lay_widgets(desktop),
            Command::WatchClips(false) => listener = None,
            Command::WatchClips(true) => match Listener::start(window.notifier()) {
                Ok(new) => listener = Some(new),
                Err(why) => log::write(&why),
            },
            Command::LookForUpdate => {
                update::look(paths, options.feed.clone(), window.notifier());
            }
            Command::Update => {
                let feed = options.feed.as_deref();
                if let Err(why) = update::begin(paths, mode, feed, options.fault) {
                    log::write(&format!("updating: {why}"));
                    next.push_back(Event::Update(Found::Stuck));
                }
            }
            Command::HideTaskbarAgain => {
                log::write("Explorer has a new taskbar, hiding it");
                // It is a new process, which the old watch doesn't see. The new watch
                // comes first, so that nothing is missed.
                watch = None;
                watch = start_watch(mode);
                report(steps.hide_again());
                // It also knows nothing of the reserved places.
                if let Some(space) = &space {
                    space.ask_again();
                }
            }
            Command::RestartGuard => {
                guard_restarts += 1;
                log::write(&format!("the guard is gone (restart {guard_restarts})"));
                let restarted = match guard_restarts {
                    1..=3 => steps.start_guard(),
                    _ => Err("it ended too often".into()),
                };
                match restarted {
                    Ok(_) => watch_guard(paths, window.notifier()),
                    // Never keep the taskbar hidden without a guard.
                    Err(why) => {
                        gave_up = Some(format!("its guard could not be started ({why})"));
                        return false;
                    }
                }
            }
            Command::Keep => {
                report(keep.set());
                steps.trial = false;
                report(switching::keep(paths));
            }
            Command::Undo => report(undo.set()),
            Command::Exit => return false,
            Command::GiveUp => {
                gave_up = Some("another program keeps showing the Windows taskbar".into());
                return false;
            }
        }
        true
    };

    let mut next = VecDeque::new();
    for command in first {
        carry_out(command, &state, &mut next);
    }
    // After the first picture, so a slow program can't delay it.
    open_windows::watch(window.notifier());
    NamedEvent::signal_existing(EVENT_UP);
    log::write("the bar is up");
    if let Some(fault) = options.fault {
        thread::sleep(Duration::from_secs(1));
        cause(fault);
    }
    window::run(|mut event| {
        if let (Event::Windows(windows), Some(title)) = (&mut event, &options.only) {
            // A number of messages can stand before it.
            windows.retain(|w| w.title.ends_with(title.as_str()));
        }
        next.push_back(event);
        while let Some(event) = next.pop_front() {
            let now = started.elapsed().as_millis() as u64;
            for command in state.handle(event, now) {
                if !carry_out(command, &state, &mut next) {
                    return false;
                }
            }
        }
        true
    });

    log::write("closing");
    // Stop listening first, or our own restore would look like Explorer's.
    drop(watch);
    drop(space);
    safety::leave(&mut steps)?;
    match gave_up {
        Some(why) if mode == Mode::Full => {
            Err(format!("{APP_NAME} has closed and the Windows taskbar is back, because {why}."))
        }
        Some(why) => {
            log::write(&format!("try: gave up because {why}"));
            Ok(String::new())
        }
        None => Ok(String::new()),
    }
}

fn report(result: Result<(), String>) {
    if let Err(why) = result {
        log::write(&why);
    }
}

/// In `--try` the bar floats above whatever is at the bottom already. In full
/// mode it gets a strip of its own at the edge.
fn read_screens(mode: Mode, space: Option<&Reservation>) -> Vec<Screen> {
    let describe = |m: monitor::Monitor| {
        let strip = |side| space.and_then(|s| s.strip_on(m.whole, side));
        let top = strip(Side::Top);
        let (above, below) = match mode {
            Mode::Full => (top.unwrap_or(m.whole), strip(Side::Bottom).unwrap_or(m.whole)),
            Mode::Try => (m.work, m.work),
        };
        Screen {
            whole: m.whole,
            dpi: m.dpi,
            primary: m.primary,
            top: above.y,
            bottom: below.y + below.height,
            owned: mode == Mode::Full,
            // Explorer can agree and still not keep the place free.
            room: top.is_some_and(|strip| m.work.y >= strip.y + strip.height),
        }
    };
    monitor::all().into_iter().map(describe).collect()
}

/// How much to reserve, in dips.
fn room(state: &State) -> [(Side, f32); 2] {
    [(Side::Top, state.reserved_above()), (Side::Bottom, state.reserved())]
}

fn wishes(screens: &[Screen], room: [(Side, f32); 2]) -> Vec<Wish> {
    let on = |s: &Screen| {
        // A bar that hides needs no room.
        let used = room.into_iter().filter(|(_, height)| *height > 0.0);
        let (monitor, dpi) = (s.whole, s.dpi);
        used.map(move |(side, height)| Wish { monitor, side, height: to_pixels(height, dpi) })
    };
    screens.iter().flat_map(on).collect()
}

/// The only way to a reserved strip. It can't be reached in `--try`.
fn reserve_space(mode: Mode, room: [(Side, f32); 2], notifier: &Notifier) -> Option<Reservation> {
    let wishes = wishes(&read_screens(mode, None), room);
    match mode {
        Mode::Full => {
            let space =
                Reservation::start(notifier.clone()).map_err(|why| log::write(&why)).ok()?;
            space.wish(wishes);
            Some(space)
        }
        Mode::Try => {
            log::write(&format!("try: this space would be reserved now: {wishes:?}"));
            None
        }
    }
}

/// `--try` never hooks the keyboard.
fn start_hook(mode: Mode, taken: Taken, state: &State, notifier: &Notifier) -> Option<Hook> {
    if mode == Mode::Try {
        return None;
    }
    let hook = Hook::start(taken, notifier.clone()).unwrap_or_else(|why| {
        log::write(&why);
        None
    })?;
    hook.above(state.is_front_above());
    Some(hook)
}

fn start_watch(mode: Mode) -> Option<taskbar::Watch> {
    if mode == Mode::Try {
        return None;
    }
    taskbar::Watch::start().map_err(|why| log::write(&why)).ok()
}

/// A thread that sleeps until the guard ends. It costs no processor time.
fn watch_guard(paths: &Paths, notifier: Notifier) {
    let guard = paths.read_guard_note().and_then(|GuardNote { guard, .. }| Process::open(guard));
    thread::spawn(move || {
        if let Some(guard) = guard {
            guard.wait(u32::MAX);
        }
        notifier.send(Event::GuardDied);
    });
}

fn watch_quit(quit: NamedEvent, notifier: Notifier) {
    thread::spawn(move || {
        quit.wait(u32::MAX);
        notifier.send(Event::QuitRequested);
    });
}

fn cause(fault: Fault) {
    log::write(&format!("test fault: {fault:?}"));
    match fault {
        Fault::Panic => panic!("asked for with --fault panic"),
        Fault::Crash => crash::crash_on_purpose(),
        Fault::Freeze => loop {
            thread::sleep(Duration::from_secs(60));
        },
        // Handed on to the next version instead.
        Fault::Update => {}
    }
}
