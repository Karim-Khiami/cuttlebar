//! Moving over from the name that the app had up to version 0.5.0. The new program
//! closes the old one, brings the settings along and takes its place. The old one
//! is only removed after the new bar has stayed. If it doesn't, the old one is
//! back.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bar_core::app::{APP_NAME, FORMER_NAME, PROGRAM};
use bar_core::cli::{Mode, UpdateArgs};
use bar_platform::autostart::{self, RunKey};
use bar_platform::sync::SingleInstance;
use bar_platform::{files, log};

use crate::paths::{Paths, forget};
use crate::{install, restore, steps, switching};

/// What belongs to the user. The state of the taskbar isn't here: the old bar
/// gives the taskbar back before it ends.
const BELONGINGS: [&str; 5] = ["config.toml", "pins.toml", "usage.toml", "note.txt", "switch.toml"];

/// How long the old bar has to stay after it was put back.
const TRIAL: Duration = Duration::from_secs(5);

/// An older version on this PC.
pub struct Former {
    pub paths: Paths,
    mode: Mode,
    was_running: bool,
}

impl Former {
    /// The one that is installed. A test copy never finds it.
    pub fn installed(paths: &Paths) -> Result<Option<Self>, String> {
        let program = if paths.is_default() { install::former_program()? } else { None };
        Ok(program.map(|program| Self::new(paths, program, Mode::Full)))
    }

    /// The one that has downloaded this program as its next version.
    pub fn asking(paths: &Paths, args: &UpdateArgs) -> Option<Self> {
        install::is_former(&args.target).then(|| Self::new(paths, args.target.clone(), args.mode))
    }

    fn new(paths: &Paths, program: PathBuf, mode: Mode) -> Self {
        let was_running = SingleInstance::exists_as(FORMER_NAME);
        Self { paths: paths.former(program), mode, was_running }
    }

    /// Where the new program goes.
    pub fn target(&self) -> Result<PathBuf, String> {
        match self.mode {
            Mode::Full => install::installed_program(),
            Mode::Try => Ok(self.paths.program.with_file_name(PROGRAM)),
        }
    }

    /// Closes the old one. `begin` then installs and starts the new one.
    pub fn replace(
        &self,
        paths: &Paths,
        begin: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        log::write(&format!("{FORMER_NAME} is called {APP_NAME} now, moving over"));
        let target = self.target()?;
        let is_new = !target.is_file();
        restore::close_running_copy(&self.paths)?;
        if self.mode == Mode::Full && self.paths.saved_state(Mode::Full).exists() {
            // It has crashed, and its guard with it.
            restore::restore_now(&self.paths)?;
        }
        // With both on this PC, the settings of the new one count.
        let brought = match is_new {
            true => bring(&self.paths.data, &paths.data),
            false => Ok(()),
        };
        let Err(why) = brought.and_then(|()| begin()) else {
            self.remove(paths, target);
            return Ok(());
        };
        log::write(&format!("{APP_NAME} doesn't work here, going back: {why}"));
        if let Err(problem) = self.come_back(paths, &target, is_new) {
            log::write(&problem);
            if self.mode == Mode::Full && !SingleInstance::exists() {
                // Without any bar, the taskbar has to be there.
                restore::restore_now(paths)?;
            }
            return Err(format!("{why}. {FORMER_NAME} didn't come back either: {problem}"));
        }
        Err(format!("{why}. {FORMER_NAME} is still installed."))
    }

    /// Nothing of the old one is left, except its folder with the settings.
    fn remove(&self, paths: &Paths, target: PathBuf) {
        let problems = match self.mode {
            Mode::Try => {
                forget(&self.paths.program);
                vec![]
            }
            Mode::Full => {
                let mut installed = paths.clone();
                installed.program = target;
                let mut problems: Vec<String> =
                    self.hand_over_login(&installed).err().into_iter().collect();
                problems.extend(install::remove(FORMER_NAME, &self.paths.program));
                steps::disarm_login_restore(FORMER_NAME);
                problems
            }
        };
        for problem in problems {
            log::write(&format!("removing {FORMER_NAME}: {problem}"));
        }
    }

    /// If the old one started at login, the new one does.
    fn hand_over_login(&self, installed: &Paths) -> Result<(), String> {
        if autostart::read(RunKey::EveryLogin, FORMER_NAME)?.is_none() {
            return Ok(());
        }
        let entry = installed.login_entry(APP_NAME, &["--i-am-supervised"]);
        autostart::write(RunKey::EveryLogin, &entry)
    }

    fn come_back(&self, paths: &Paths, target: &Path, is_new: bool) -> Result<(), String> {
        restore::close_running_copy(paths)?;
        restore::wait_for_guard(paths);
        match self.mode {
            Mode::Try => forget(target),
            Mode::Full => {
                if is_new {
                    for problem in install::remove(APP_NAME, target) {
                        log::write(&problem);
                    }
                }
                if let Err(problem) = switching::follow(&self.paths) {
                    log::write(&problem);
                }
            }
        }
        if !self.was_running {
            return Ok(());
        }
        let args = match self.mode {
            Mode::Full => "--i-am-supervised",
            Mode::Try => "--try",
        };
        switching::start_and_stay(&self.paths, &[args], TRIAL)?;
        log::write(&format!("{FORMER_NAME} is back"));
        Ok(())
    }
}

/// Takes over the settings of a version that is gone, for example because a virus
/// scanner has deleted it. Only on the first start.
pub fn bring_leftovers(paths: &Paths) -> Result<(), String> {
    leftovers(paths).map_or(Ok(()), |folder| bring(&folder, &paths.data))
}

/// The folder with the settings of an older version, if they are still needed.
pub fn leftovers(paths: &Paths) -> Option<PathBuf> {
    let former = paths.former(PathBuf::new());
    let needed = paths.is_default() && !paths.settings_file().exists();
    (needed && former.settings_file().exists()).then_some(former.data)
}

/// Copies the user's files. The old ones stay where they are.
fn bring(from: &Path, to: &Path) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    for name in BELONGINGS {
        let (file, part) = (from.join(name), to.join(name).with_extension("part"));
        if file.is_file() {
            // Without a look inside: a damaged file isn't a reason to stop here.
            fs::create_dir_all(to)
                .and_then(|()| fs::copy(&file, &part))
                .and_then(|_| files::replace(&part, &to.join(name)))
                .map_err(|e| format!("bringing {} along: {e}", file.display()))?;
            log::write(&format!("brought {name} along"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_come_along_and_stay_where_they_were() {
        let folder = std::env::temp_dir().join(format!("bar-former-{}", std::process::id()));
        let (old, new) = (folder.join("old"), folder.join("new"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        for name in ["config.toml", "note.txt", "taskbar.toml"] {
            fs::write(old.join(name), name).unwrap();
        }
        fs::write(new.join("note.txt"), "from a look beside the taskbar").unwrap();
        bring(&old, &new).unwrap();
        let read = |name: &str| fs::read_to_string(new.join(name));
        assert_eq!(read("config.toml").unwrap(), "config.toml");
        assert_eq!(read("note.txt").unwrap(), "note.txt");
        assert!(read("pins.toml").is_err(), "it wasn't there before");
        assert!(read("taskbar.toml").is_err(), "the state belongs to the copy that wrote it");
        assert_eq!(fs::read_dir(&old).unwrap().count(), 3);
        // A folder that isn't there is a PC that never had the old version.
        bring(&folder.join("nothing"), &new).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }
}
