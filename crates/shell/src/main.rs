//! The program. One file with several jobs: the bar, its guard, and the
//! commands that restore the taskbar or switch between shells.

// No console window. `console::attach` borrows the terminal's when there is one.
#![windows_subsystem = "windows"]

mod former;
mod guard;
mod install;
mod live;
mod main_process;
mod paths;
mod render;
mod restore;
mod sea;
mod steps;
mod switching;
mod update;
mod welcome;

use bar_core::cli::{self, Command, Mode};
use bar_platform::{console, log};

use paths::Paths;

/// Of the crates that are part of the program. `tools/release.py` writes the file.
const LICENCES: &str = include_str!("../licences.txt");

/// Success, or a message for the person who typed the command.
type Outcome = Result<String, String>;

fn main() {
    let parsed = cli::parse(std::env::args().skip(1));
    let silent = parsed.as_ref().is_ok_and(|i| i.command.is_silent());
    let is_guard = parsed.as_ref().is_ok_and(|i| matches!(i.command, Command::Guard(_)));
    let has_console = !silent && !is_guard && console::attach();
    let outcome = parsed.and_then(|invocation| {
        let paths = Paths::new(invocation.data_dir)?;
        run(invocation.command, &paths, has_console)
    });
    let code = match outcome {
        Ok(text) => {
            if has_console && !text.is_empty() {
                println!("{text}");
            }
            0
        }
        Err(text) => {
            log::write(&format!("stopped: {text}"));
            if has_console {
                println!("{text}");
            } else if !silent {
                console::message_box(&text);
            }
            1
        }
    };
    std::process::exit(code);
}

fn run(command: Command, paths: &Paths, has_console: bool) -> Outcome {
    match command {
        Command::Help => Ok(cli::HELP.into()),
        Command::Licences => Ok(LICENCES.into()),
        Command::Setup { supervised, dry_run } => welcome::set_up(paths, supervised, dry_run),
        // A double click. With a data folder of its own it is a test copy.
        Command::Run(Mode::Full, options)
            if !options.supervised && !has_console && paths.is_default() =>
        {
            welcome::show(paths)
        }
        Command::Run(mode, options) => main_process::run(paths, mode, &options),
        Command::Restore { after_login, dry_run } => restore::command(paths, after_login, dry_run),
        Command::Quit => restore::quit(),
        Command::Switch { supervised, dry_run } => switching::switch(paths, supervised, dry_run),
        Command::Undo { dry_run } => switching::undo(paths, dry_run),
        Command::Start { supervised } => switching::start(paths, supervised),
        Command::Install { dry_run } => install::install(paths, dry_run),
        Command::Uninstall { dry_run } => install::uninstall(paths, dry_run),
        Command::Render { view, file, style, theme, plain, clear } => {
            render::command(paths, view, &file, style, theme, plain, clear)
        }
        Command::LaunchGuard(args) => guard::launch(paths, &args),
        Command::Guard(args) => guard::run(paths, &args),
        Command::Update(args, fault) => update::run(paths, &args, fault),
    }
}
