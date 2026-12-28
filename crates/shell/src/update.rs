//! Updating by itself. The running bar looks for a signed offer, puts the new
//! program next to its settings and starts it with `--update`. The new program
//! closes the bar and takes its place. If its own bar doesn't come up and stay,
//! it puts the old one back and remembers not to try that version again.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use bar_core::app::APP_NAME;
use bar_core::cli::{Fault, Mode, UpdateArgs};
use bar_core::state::Event;
use bar_core::update::{self as rules, Found, Offer, Source, Version};
use bar_platform::process::{self, Job};
use bar_platform::sync::SingleInstance;
use bar_platform::window::Notifier;
use bar_platform::{away, crash, files, log, net, signed};

use crate::paths::{Paths, forget};
use crate::{Outcome, install, restore, switching};

/// How long a new bar has to stay before its update counts as good.
const TRIAL: Duration = Duration::from_secs(10);

/// What lies in the folder for updates.
struct Files {
    offer: PathBuf,
    new: PathBuf,
    /// The program that was there before, until the new one has proved itself.
    old: PathBuf,
    /// The version that was put back.
    refused: PathBuf,
}

impl Files {
    fn of(paths: &Paths) -> Self {
        let folder = paths.data.join("update");
        // The installer takes the name of the program from the file.
        let name = "tidebar.exe";
        Self {
            offer: folder.join("offer.toml"),
            new: folder.join(name),
            old: folder.join("old").join(name),
            refused: folder.join("refused.txt"),
        }
    }
}

/// Only the installed program replaces itself. A test copy gets a folder.
pub fn source(paths: &Paths, mode: Mode, feed: Option<&Path>) -> Source {
    let is_installed = || {
        let program = install::installed_program(paths);
        paths.is_default() && program.is_ok_and(|p| install::is_same(&p, &paths.program))
    };
    match (feed, mode) {
        (Some(_), _) => Source::Folder,
        (None, Mode::Full) if is_installed() => Source::Web,
        _ => Source::Nowhere,
    }
}

/// On a thread of its own, because the network can take long.
pub fn look(paths: &Paths, feed: Option<PathBuf>, notifier: Notifier) {
    let paths = paths.clone();
    thread::spawn(move || {
        let found = look_now(&paths, feed.as_deref()).unwrap_or_else(|why| {
            log::write(&format!("looking for a new version: {why}"));
            Found::Failed
        });
        notifier.send(Event::Update(found));
    });
}

fn look_now(paths: &Paths, feed: Option<&Path>) -> Result<Found, String> {
    let files = Files::of(paths);
    let text = match feed {
        Some(folder) => read(&folder.join("update.toml"))?,
        None => net::get(rules::PAGE, rules::OFFER, 4_000)?,
    };
    let text = String::from_utf8(text).map_err(|_| "the offer isn't text")?;
    let offer = checked(&text, feed)?;
    let refused = fs::read_to_string(&files.refused).ok().and_then(|t| Version::parse(&t));
    if offer.version <= Version::own() || refused == Some(offer.version) {
        log::write(&format!("{} is the newest version for this PC", Version::own()));
        clean(paths);
        return Ok(Found::Nothing);
    }
    if !is_the_one(&files.new, &offer) {
        let program = match feed {
            Some(folder) => read(&folder.join("tidebar.exe"))?,
            None => net::get(rules::STORE, &offer.path(), offer.size)?,
        };
        if program.len() != offer.size || signed::sha256(&program)? != offer.sha256 {
            return Err(format!("the file for {} isn't the one that was signed", offer.version));
        }
        write(&files.new, &program)?;
        log::write(&format!("version {} is ready", offer.version));
    }
    files::write_safely(&files.offer, &text)?;
    Ok(Found::Ready)
}

/// An offer counts only with the signature of the person who releases.
fn checked(text: &str, feed: Option<&Path>) -> Result<Offer, String> {
    let offer = Offer::from_text(text)?;
    // A test has a key of its own. Its folder comes from the command line, and
    // the bar takes that only with --try.
    let key = match feed {
        Some(folder) => String::from_utf8_lossy(&read(&folder.join("key.txt"))?).into_owned(),
        None => rules::KEY.into(),
    };
    let key = rules::from_hex(&key).ok_or("the key can't be read")?;
    match signed::is_signed(&offer.signed_text(), &offer.signature, &key)? {
        true => Ok(offer),
        false => Err("the offer isn't signed with the right key".into()),
    }
}

fn is_the_one(file: &Path, offer: &Offer) -> bool {
    fs::read(file).is_ok_and(|p| signed::sha256(&p).is_ok_and(|sum| sum == offer.sha256))
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    fs::read(file).map_err(|e| format!("reading {}: {e}", file.display()))
}

/// First under another name, so there is never half a program.
fn write(file: &Path, content: &[u8]) -> Result<(), String> {
    let fail = |e| format!("writing {}: {e}", file.display());
    let part = file.with_extension("part");
    fs::create_dir_all(file.parent().ok_or("the file has no folder")?).map_err(fail)?;
    fs::write(&part, content).map_err(fail)?;
    files::replace(&part, file).map_err(fail)
}

/// Deletes what an update has left behind. The note about a refused version stays.
fn clean(paths: &Paths) {
    let files = Files::of(paths);
    for file in [&files.offer, &files.new, &files.old] {
        forget(file);
    }
    if let Some(folder) = files.old.parent() {
        // Only an empty folder is removed.
        let _ = fs::remove_dir(folder);
    }
}

/// For `--uninstall`.
pub fn forget_all(paths: &Paths) {
    clean(paths);
    let refused = Files::of(paths).refused;
    forget(&refused);
    if let Some(folder) = refused.parent() {
        let _ = fs::remove_dir(folder);
    }
}

/// Starts the new program if nobody has used the PC for so many minutes. `None`
/// if somebody does. The new program closes this one.
pub fn begin(
    paths: &Paths,
    mode: Mode,
    rest: u32,
    feed: Option<&Path>,
    fault: Option<Fault>,
) -> Option<Found> {
    if rest > 0 && away::idle_minutes().is_none_or(|idle| idle < rest) {
        return None;
    }
    let files = Files::of(paths);
    let start = || {
        // Once more, because the file has been lying there for a while.
        let offer = checked(&String::from_utf8_lossy(&read(&files.offer)?), feed)?;
        if offer.version <= Version::own() || !is_the_one(&files.new, &offer) {
            return Err("the new program isn't the one that was signed any more".to_string());
        }
        log::write(&format!("updating from {} to {}", Version::own(), offer.version));
        let args = UpdateArgs { target: paths.program.clone(), mode, version: offer.version };
        let mut args = args.to_args();
        if fault == Some(Fault::Update) {
            args.extend(["--fault".into(), "crash".into()]);
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        process::start(&files.new, &paths.arguments(&args), Job::Leave)
    };
    if let Err(why) = start() {
        log::write(&format!("updating: {why}"));
    }
    Some(Found::Started)
}

/// `--update`, inside the new program.
pub fn run(paths: &Paths, args: &UpdateArgs, fault: Option<Fault>) -> Outcome {
    paths.start_log("update");
    crash::install();
    let files = Files::of(paths);
    // Everything that can fail easily comes before the bar is closed.
    write(&files.old, &read(&args.target)?)?;
    restore::close_running_copy(paths)?;
    let mut installed = paths.clone();
    installed.program = args.target.clone();
    if let Err(why) = put(paths, args) {
        // Something like a full disk. It can be better the next time.
        log::write(&format!("{} could not be installed, going back: {why}", args.version));
    } else if let Err(why) = start(&installed, args.mode, fault) {
        log::write(&format!("{} doesn't work here, going back: {why}", args.version));
        if let Err(why) = files::write_safely(&files.refused, &args.version.to_string()) {
            log::write(&why);
        }
    } else {
        log::write(&format!("updated to {}", args.version));
        return Ok(String::new());
    }
    paths.start_log("update");
    let back = go_back(paths, &files.old, &installed, args.mode);
    if back.is_err() && args.mode == Mode::Full {
        // Without any bar, the taskbar has to be there.
        restore::restore_now(paths)?;
    }
    back.map(|()| String::new())
}

/// This program takes the place of the old one.
fn put(paths: &Paths, args: &UpdateArgs) -> Result<(), String> {
    match args.mode {
        Mode::Full => install::install(paths, false).map(|_| ()),
        // A test copy has no shortcuts and isn't in the list of apps.
        Mode::Try => write(&args.target, &read(&paths.program)?),
    }
}

fn start(installed: &Paths, mode: Mode, fault: Option<Fault>) -> Result<(), String> {
    let mut args = vec![match mode {
        Mode::Full => "--i-am-supervised",
        Mode::Try => "--try",
    }];
    if fault.is_some() {
        args.extend(["--fault", "crash"]);
    }
    switching::start_and_stay(installed, &args, TRIAL)
}

fn go_back(paths: &Paths, old: &Path, installed: &Paths, mode: Mode) -> Result<(), String> {
    if SingleInstance::exists() {
        restore::close_running_copy(paths)?;
    }
    restore::wait_for_guard(paths);
    match mode {
        // The old program knows best how it was installed.
        Mode::Full => {
            let install = process::start(old, &["--install"], Job::Leave)?;
            if !install.wait(30_000) || install.exit_code() != 0 {
                return Err(format!("the old {APP_NAME} could not be installed again"));
            }
        }
        Mode::Try => write(&installed.program, &read(old)?)?,
    }
    start(installed, mode, None)?;
    log::write("the old version is back");
    Ok(())
}
