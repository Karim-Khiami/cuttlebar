//! The command line, turned into a value the program can match on.

use std::path::PathBuf;

use crate::guard::ProcessIdentity;
use crate::style::StyleName;
use crate::theme::Theme;
use crate::update::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Runs beside the normal taskbar and changes nothing.
    Try,
    /// Hides the taskbar.
    Full,
}

/// What `--render` can draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewName {
    Bar,
    /// All styles below each other.
    Styles,
    /// The five themes with a name, in the same way.
    Themes,
    /// The bar with an app's right-click menu.
    Menu,
    /// The same menu for a browser with a certain profile open.
    Profile,
    /// The bar while an icon is pulled to another place.
    Order,
    /// A folder on the bar, with its panel open.
    Folder,
    /// Unread messages, and the volume of one app.
    Badges,
    /// The pill's panel.
    Pill,
    /// The windows of an app above its icon.
    Preview,
    Quick,
    Wifi,
    Sounds,
    Day,
    Settings,
    Extras,
    Clips,
    Load,
    /// The strip at the top with its menu.
    Top,
    /// The widgets on the desktop.
    Desk,
    Note,
    /// The buttons over another program's own.
    Titles,
    /// All windows, as for Alt+Tab.
    Windows,
    /// Start with all apps.
    Start,
    /// Start while something is searched.
    Search,
    /// Start while a timer is typed.
    Timer,
    /// Start while units are converted.
    Units,
    /// The page of the settings about searching.
    Web,
    /// The page of the settings about keys.
    Shortcuts,
    /// A right click on an app in Start.
    AppMenu,
    /// The page of the settings about the bar.
    BarPage,
    /// The question after a switch from the other shell.
    Prompt,
    /// The notice about a new version.
    Update,
}

impl ViewName {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "bar" => Some(Self::Bar),
            "styles" => Some(Self::Styles),
            "themes" => Some(Self::Themes),
            "menu" => Some(Self::Menu),
            "profile" => Some(Self::Profile),
            "order" => Some(Self::Order),
            "folder" => Some(Self::Folder),
            "badges" => Some(Self::Badges),
            "pill" => Some(Self::Pill),
            "preview" => Some(Self::Preview),
            "quick" => Some(Self::Quick),
            "wifi" => Some(Self::Wifi),
            "sounds" => Some(Self::Sounds),
            "day" => Some(Self::Day),
            "settings" => Some(Self::Settings),
            "extras" => Some(Self::Extras),
            "clips" => Some(Self::Clips),
            "load" => Some(Self::Load),
            "top" => Some(Self::Top),
            "desk" => Some(Self::Desk),
            "note" => Some(Self::Note),
            "titles" => Some(Self::Titles),
            "windows" => Some(Self::Windows),
            "start" => Some(Self::Start),
            "timer" => Some(Self::Timer),
            "units" => Some(Self::Units),
            "web" => Some(Self::Web),
            "shortcuts" => Some(Self::Shortcuts),
            "appmenu" => Some(Self::AppMenu),
            "barpage" => Some(Self::BarPage),
            "search" => Some(Self::Search),
            "prompt" => Some(Self::Prompt),
            "update" => Some(Self::Update),
            _ => None,
        }
    }
}

/// Faults that a test can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Panic,
    Crash,
    Freeze,
    /// The next version crashes right after an update.
    Update,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// Full mode refuses to start without this, so nobody starts it by accident.
    pub supervised: bool,
    /// Ask "Keep?" and go back if nobody answers.
    pub trial: bool,
    pub fault: Option<Fault>,
    /// For tests that click: the bar knows no window but the ones with this
    /// title, so a wrong click can't reach the user's own windows.
    pub only: Option<String>,
    /// For the test of updates: they come from this folder.
    pub feed: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardArgs {
    pub main: ProcessIdentity,
    pub mode: Mode,
    pub trial: bool,
}

/// What the running bar tells the program that takes its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateArgs {
    /// The file to replace.
    pub target: PathBuf,
    pub mode: Mode,
    pub version: Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run(Mode, RunOptions),
    Restore {
        after_login: bool,
        dry_run: bool,
    },
    Quit,
    Switch {
        supervised: bool,
        dry_run: bool,
    },
    Undo {
        dry_run: bool,
    },
    /// What the shortcut does: switches if there is something to switch from.
    Start {
        supervised: bool,
    },
    Install {
        dry_run: bool,
    },
    Uninstall {
        dry_run: bool,
    },
    /// What a double click does after a yes.
    Setup {
        supervised: bool,
        dry_run: bool,
    },
    Licences,
    Render {
        view: ViewName,
        file: PathBuf,
        /// Instead of the ones in the settings.
        style: Option<StyleName>,
        theme: Option<Theme>,
        /// Without the user's wallpaper and pins.
        plain: bool,
        /// Without anything behind it.
        clear: bool,
    },
    /// Short-lived: starts the guard and exits, so the guard has no living parent.
    LaunchGuard(GuardArgs),
    Guard(GuardArgs),
    /// A new version puts itself in the place of the old one.
    Update(UpdateArgs, Option<Fault>),
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// Where settings, state and logs go instead of the default folder.
    pub data_dir: Option<PathBuf>,
    pub command: Command,
}

pub const HELP: &str = "\
Usage: cuttlebar.exe [command]

  --try                 Run beside the normal taskbar. Hides nothing, hooks nothing.
  --restore             Bring the Windows taskbar back.
  --quit                Close the running copy.
  --switch              Close WacOS and start this app instead, with a way back.
  --undo                Go back to WacOS.
  --start               What the shortcut does: --switch the first time, and then
                        just start.
  --install             Copy the program to your own programs folder and add it to
                        the Start menu and to Settings > Apps.
  --setup               Install, or update what is installed, and start it. A double
                        click on the file does this after you said yes.
  --uninstall           Go back to how it was and remove all of that. Your settings stay.
  --licences            Show the licences of what the program is made of.
  --render VIEW FILE    Draw a view into a PNG file. Views: bar, menu, pill, start,
                        search, preview, windows, quick, wifi, sounds, day, settings,
                        extras, clips, load, top, desk, note, titles, prompt, update,
                        profile, order, folder, badges,
                        barpage, styles, themes, timer, units, web, shortcuts,
                        appmenu.

  --dry-run             With --restore, --switch, --undo, --install, --setup or
                        --uninstall: only say what would happen.
  --style NAME          With --render: the style, like harbor or skiff.
  --theme NAME          With --render: dark, light, midnight, aurora, ember, blossom or sand.
  --plain               With --render: a drawn sea and a few apps of Windows instead
                        of your wallpaper and your pins.
  --clear               With --render: nothing behind the view, to put it on
                        another picture.
  --data-dir FOLDER     Keep settings, state and logs in this folder.

The first start: a double click on the file, which asks what you want. Without a
command the app starts in full mode, which hides the taskbar. That also needs
--i-am-supervised, so nothing hides the taskbar by accident.";

/// Reads the arguments after the program name.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Invocation, String> {
    let mut args = args.into_iter();
    let mut data_dir = None;
    let mut run = RunOptions::default();
    let (mut dry_run, mut after_login) = (false, false);
    let (mut main, mut mode, mut version) = (None, None, None);
    let mut target = None;
    let mut words: Vec<String> = Vec::new();
    let mut render = None;
    let (mut style, mut theme, mut plain, mut clear) = (None, None, false, false);

    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
        match arg.as_str() {
            "--data-dir" => data_dir = Some(PathBuf::from(value("a folder")?)),
            "--i-am-supervised" => run.supervised = true,
            "--trial" => run.trial = true,
            "--dry-run" => dry_run = true,
            "--plain" => plain = true,
            "--clear" => clear = true,
            "--after-login" => after_login = true,
            "--fault" => {
                run.fault = Some(match value("panic, crash, freeze or update")?.as_str() {
                    "panic" => Fault::Panic,
                    "crash" => Fault::Crash,
                    "freeze" => Fault::Freeze,
                    "update" => Fault::Update,
                    other => return Err(format!("unknown fault: {other}")),
                })
            }
            "--only" => run.only = Some(value("a window title")?),
            "--feed" => run.feed = Some(PathBuf::from(value("a folder")?)),
            "--update" => {
                target = Some(PathBuf::from(value("a program")?));
                words.push(arg);
            }
            "--version" => {
                let text = value("a version")?;
                version = Some(Version::parse(&text).ok_or(format!("no version: {text}"))?);
            }
            "--main" => main = Some(value("a process identity")?.parse::<ProcessIdentity>()?),
            "--mode" => {
                mode = Some(match value("try or full")?.as_str() {
                    "try" => Mode::Try,
                    "full" => Mode::Full,
                    other => return Err(format!("unknown mode: {other}")),
                })
            }
            "--render" => {
                let view = value("a view and a file")?;
                let view = ViewName::parse(&view).ok_or(format!("unknown view: {view}"))?;
                render = Some((view, PathBuf::from(value("a view and a file")?)));
                words.push(arg);
            }
            "--style" => {
                let name = value("a name")?;
                style = Some(StyleName::parse(&name).ok_or(format!("unknown style: {name}"))?);
            }
            "--theme" => {
                let name = value("a name")?;
                theme = Some(Theme::parse(&name).ok_or(format!("unknown theme: {name}"))?);
            }
            "--try" | "--restore" | "--quit" | "--switch" | "--undo" | "--start" | "--install"
            | "--uninstall" | "--setup" | "--licences" | "--guard" | "--launch-guard"
            | "--help" | "-h" | "/?" => words.push(arg),
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if words.len() > 1 {
        return Err(format!("{} and {} can't be combined", words[0], words[1]));
    }
    let word = words.first().map(String::as_str);
    let supervised = run.supervised;
    let can_be_dry = ["--restore", "--switch", "--undo", "--install", "--setup", "--uninstall"];
    if dry_run && !word.is_some_and(|word| can_be_dry.contains(&word)) {
        return Err(format!("--dry-run only works with {}", can_be_dry.join(", ")));
    }
    if run.only.is_some() && word != Some("--try") {
        return Err("--only only works with --try".into());
    }
    if run.feed.is_some() && (word != Some("--try") || data_dir.is_none()) {
        return Err("--feed only works with --try and --data-dir".into());
    }
    let look = style.is_some() || theme.is_some() || plain || clear;
    if look && word != Some("--render") {
        return Err("--style, --theme, --plain and --clear only work with --render".into());
    }
    let guard = |trial| {
        Ok::<_, String>(GuardArgs {
            main: main.ok_or("--main is missing")?,
            mode: mode.ok_or("--mode is missing")?,
            trial,
        })
    };
    let command = match word {
        None => Command::Run(Mode::Full, run),
        Some("--try") => Command::Run(Mode::Try, run),
        Some("--restore") => Command::Restore { after_login, dry_run },
        Some("--quit") => Command::Quit,
        Some("--switch") => Command::Switch { supervised, dry_run },
        Some("--undo") => Command::Undo { dry_run },
        Some("--start") => Command::Start { supervised },
        Some("--install") => Command::Install { dry_run },
        Some("--uninstall") => Command::Uninstall { dry_run },
        Some("--setup") => Command::Setup { supervised, dry_run },
        Some("--licences") => Command::Licences,
        Some("--render") => {
            let (view, file) = render.ok_or("--render needs a view and a file")?;
            Command::Render { view, file, style, theme, plain, clear }
        }
        Some("--guard") => Command::Guard(guard(run.trial)?),
        Some("--update") => {
            let args = UpdateArgs {
                target: target.ok_or("--update needs a program")?,
                mode: mode.ok_or("--mode is missing")?,
                version: version.ok_or("--version is missing")?,
            };
            Command::Update(args, run.fault)
        }
        Some("--launch-guard") => Command::LaunchGuard(guard(run.trial)?),
        Some(_) => Command::Help,
    };
    Ok(Invocation { data_dir, command })
}

impl Command {
    /// Nobody watches these start, so problems only go into the log.
    pub fn is_silent(&self) -> bool {
        match self {
            Self::LaunchGuard(_) | Self::Update(..) => true,
            Self::Run(_, options) => options.trial,
            _ => false,
        }
    }
}

impl GuardArgs {
    /// The arguments that make `parse` return the same values again.
    pub fn to_args(&self, word: &str) -> Vec<String> {
        let mode = match self.mode {
            Mode::Try => "try",
            Mode::Full => "full",
        };
        let mut args: Vec<String> =
            [word, "--main", &self.main.to_string(), "--mode", mode].map(String::from).into();
        if self.trial {
            args.push("--trial".into());
        }
        args
    }
}

impl UpdateArgs {
    /// The arguments that make `parse` return the same values again.
    pub fn to_args(&self) -> Vec<String> {
        let mode = match self.mode {
            Mode::Try => "try",
            Mode::Full => "full",
        };
        let target = self.target.to_string_lossy().into_owned();
        let version = self.version.to_string();
        ["--update".into(), target, "--mode".into(), mode.into(), "--version".into(), version]
            .into()
    }
}

/// The whole command line for a program.
pub fn command_line<S: AsRef<str>>(program: &str, args: &[S]) -> String {
    let args = join_arguments(args);
    if args.is_empty() { format!("\"{program}\"") } else { format!("\"{program}\" {args}") }
}

/// Quotes arguments the way `CommandLineToArgvW` and Rust read them back.
pub fn join_arguments<S: AsRef<str>>(args: &[S]) -> String {
    let mut line = String::new();
    for arg in args {
        let arg = arg.as_ref();
        if !line.is_empty() {
            line.push(' ');
        }
        if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
            line.push_str(arg);
            continue;
        }
        line.push('"');
        let mut backslashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => backslashes += 1,
                '"' => {
                    // Backslashes before a quote are doubled, and the quote is escaped.
                    line.push_str(&"\\".repeat(backslashes + 1));
                    backslashes = 0;
                }
                _ => backslashes = 0,
            }
            line.push(c);
        }
        line.push_str(&"\\".repeat(backslashes));
        line.push('"');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str) -> Result<Invocation, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn no_arguments_means_full_mode_without_approval() {
        let Command::Run(mode, options) = p("").unwrap().command else { panic!() };
        assert_eq!(mode, Mode::Full);
        assert!(!options.supervised);
    }

    #[test]
    fn only_one_window_is_for_try_mode() {
        let Command::Run(Mode::Try, options) = p("--try --only Test").unwrap().command else {
            panic!()
        };
        assert_eq!(options.only.as_deref(), Some("Test"));
        assert!(p("--only Test").is_err());
        assert!(p("--try --only").is_err());
    }

    #[test]
    fn try_mode_takes_a_fault_and_a_folder() {
        let got = p("--try --fault panic --data-dir C:\\x").unwrap();
        assert_eq!(got.data_dir, Some(PathBuf::from("C:\\x")));
        let Command::Run(Mode::Try, options) = got.command else { panic!() };
        assert_eq!(options.fault, Some(Fault::Panic));
    }

    #[test]
    fn two_commands_are_refused() {
        assert!(p("--try --restore").is_err());
        assert!(p("--quit --undo").is_err());
    }

    #[test]
    fn dry_run_is_refused_where_it_would_be_ignored() {
        assert!(p("--try --dry-run").is_err());
        assert!(p("--dry-run").is_err());
        assert!(p("--start --dry-run").is_err());
        assert_eq!(p("--install --dry-run").unwrap().command, Command::Install { dry_run: true });
        assert!(p("--switch --dry-run").is_ok());
    }

    #[test]
    fn typing_mistakes_never_start_full_mode() {
        assert!(p("--tyr").is_err());
        assert!(p("restore").is_err());
        assert!(p("--render bar").is_err());
        assert!(p("--render nothing x.png").is_err());
        assert!(p("--try --plain").is_err());
        assert!(p("--render bar x.png --plain --theme sand").is_ok());
    }

    #[test]
    fn guard_arguments_survive_the_round_trip() {
        for trial in [false, true] {
            let args = GuardArgs {
                main: ProcessIdentity { pid: 7, created: 99 },
                mode: Mode::Full,
                trial,
            };
            let got = parse(args.to_args("--guard")).unwrap().command;
            assert_eq!(got, Command::Guard(args.clone()));
            let got = parse(args.to_args("--launch-guard")).unwrap().command;
            assert_eq!(got, Command::LaunchGuard(args));
        }
    }

    #[test]
    fn update_arguments_survive_the_round_trip() {
        let version = Version::parse("1.2.3").unwrap();
        let args = UpdateArgs { target: r"C:\a b\x.exe".into(), mode: Mode::Full, version };
        let got = parse(args.to_args()).unwrap().command;
        assert_eq!(got, Command::Update(args, None));
        assert!(p("--update x.exe --mode full").is_err());
        assert!(p("--update x.exe --mode full --version 1.x").is_err());
    }

    #[test]
    fn a_folder_with_updates_is_for_test_copies() {
        assert!(p("--try --feed x").is_err());
        assert!(p("--feed x --data-dir y").is_err());
        assert!(p("--try --feed x --data-dir y").is_ok());
    }

    #[test]
    fn guard_without_a_process_is_refused() {
        assert!(p("--guard --mode full").is_err());
        assert!(p("--guard --main 1:2").is_err());
    }

    #[test]
    fn quoting_follows_the_windows_rules() {
        assert_eq!(command_line("a b.exe", &["x"]), "\"a b.exe\" x");
        assert_eq!(command_line("p", &["C:\\my dir\\"]), "\"p\" \"C:\\my dir\\\\\"");
        assert_eq!(command_line("p", &["a\"b"]), "\"p\" \"a\\\"b\"");
        assert_eq!(command_line("p", &[""]), "\"p\" \"\"");
        assert_eq!(command_line("p", &["C:\\plain\\"]), "\"p\" C:\\plain\\");
    }
}
