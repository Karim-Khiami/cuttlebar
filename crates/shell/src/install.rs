//! `--install` and `--uninstall`. Everything goes into places that belong to
//! the user, so no administrator rights are needed.

use std::fs;
use std::path::{Path, PathBuf};

use bar_core::app::{APP_NAME, FORMER_NAME, PROGRAM};
use bar_core::cli::{Mode, command_line, join_arguments};
use bar_platform::autostart::{self, RunKey};
use bar_platform::registry::{self, Value};
use bar_platform::sync::SingleInstance;
use bar_platform::{crash, files, log, shortcut};

use crate::paths::Paths;
use crate::{Outcome, restore, switching, update};

/// Where everything goes. The test has places of its own.
struct Places {
    program: PathBuf,
    menu: PathBuf,
    /// The name in the list of apps.
    id: String,
    /// The name of the app, now or up to version 0.5.0.
    name: &'static str,
}

impl Places {
    fn real() -> Result<Self, String> {
        Self::of(APP_NAME, shortcut::programs()?.join(APP_NAME).join(PROGRAM))
    }

    fn of(name: &'static str, program: PathBuf) -> Result<Self, String> {
        Ok(Self { program, menu: shortcut::start_menu()?.join(name), id: name.into(), name })
    }

    /// Name, arguments and description of every shortcut.
    fn shortcuts(&self) -> [(String, &'static [&'static str], String); 3] {
        let name = self.name;
        [
            (
                name.into(),
                &["--start", "--i-am-supervised"],
                format!("Puts {name} in the place of the Windows taskbar"),
            ),
            (
                format!("{name} beside the taskbar"),
                &["--try"],
                format!("{name} for a look, without hiding anything"),
            ),
            (
                "Restore the Windows taskbar".into(),
                &["--restore"],
                "Brings the Windows taskbar back at any time".into(),
            ),
        ]
    }

    fn write(&self, paths: &Paths) -> Result<(), String> {
        let folder = self.program.parent().ok_or("the program has no folder")?;
        fs::create_dir_all(folder).map_err(|e| format!("making {}: {e}", folder.display()))?;
        if !is_same(&paths.program, &self.program) {
            // First next to the old one, so a full disk leaves the old one whole.
            let new = self.program.with_extension("new");
            let fail = |e| format!("copying to {}: {e}", self.program.display());
            // Only the content, like every installer. A copy would also take along
            // the mark of a downloaded file, and Windows would ask at every login.
            fs::read(&paths.program).and_then(|all| fs::write(&new, all)).map_err(fail)?;
            files::replace(&new, &self.program).map_err(fail)?;
        }
        fs::create_dir_all(&self.menu).map_err(|e| format!("the Start menu: {e}"))?;
        for (name, args, description) in self.shortcuts() {
            let args = join_arguments(&paths.arguments(args));
            let file = self.menu.join(format!("{name}.lnk"));
            shortcut::create(&file, &self.program, &args, &description)?;
        }
        let program = self.program.to_string_lossy();
        let size = fs::metadata(&self.program).map(|m| m.len() / 1024).unwrap_or(0);
        let text = |text: &str| Value::Text(text.into());
        let remove = command_line(&program, &paths.arguments(&["--uninstall"]));
        let values = [
            ("DisplayName", text(self.name)),
            ("DisplayVersion", text(env!("CARGO_PKG_VERSION"))),
            ("DisplayIcon", text(&program)),
            ("InstallLocation", text(&folder.to_string_lossy())),
            ("UninstallString", Value::Text(remove)),
            ("EstimatedSize", Value::Number(size as u32)),
            ("NoModify", Value::Number(1)),
            ("NoRepair", Value::Number(1)),
        ];
        registry::list_app(&self.id, &values)
    }

    /// Goes on after a problem, so that as much as possible is gone.
    fn remove(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (name, _, _) in self.shortcuts() {
            gone(&self.menu.join(format!("{name}.lnk")), &mut problems);
        }
        // Only an empty folder is removed, here and below.
        let _ = fs::remove_dir(&self.menu);
        problems.extend(registry::unlist_app(&self.id).err());
        if self.program.exists() && fs::remove_file(&self.program).is_err() {
            // Windows doesn't delete a program that runs, but it lets us move it.
            let name = format!("{}-removed-{}.exe", self.name, std::process::id());
            let rest = std::env::temp_dir().join(name);
            if let Err(e) = fs::rename(&self.program, rest) {
                problems.push(format!("removing {}: {e}", self.program.display()));
            }
        }
        if let Some(folder) = self.program.parent() {
            let _ = fs::remove_dir(folder);
        }
        problems
    }

    fn describe(&self) -> String {
        let names = self.shortcuts().map(|(name, ..)| format!("\"{name}\"")).join(", ");
        format!(
            "  the program   {}\n  shortcuts     {} in {}\n  list of apps  \"{}\" in Settings > Apps",
            self.program.display(),
            names,
            self.menu.display(),
            self.id,
        )
    }
}

pub fn is_same(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

fn gone(file: &Path, problems: &mut Vec<String>) {
    if let Err(e) = fs::remove_file(file)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        problems.push(format!("removing {}: {e}", file.display()));
    }
}

/// Where the program is, or would be, after `--install`.
pub fn installed_program() -> Result<PathBuf, String> {
    Places::real().map(|places| places.program)
}

/// The installed program of an older version. It has the name of the file that
/// was downloaded, and a browser may have put a number into that.
pub fn former_program() -> Result<Option<PathBuf>, String> {
    let Ok(folder) = fs::read_dir(shortcut::programs()?.join(FORMER_NAME)) else {
        return Ok(None);
    };
    Ok(folder.flatten().map(|file| file.path()).find(|file| is_former(file)))
}

/// Has this program the former name?
pub fn is_former(program: &Path) -> bool {
    let name = program.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.starts_with(&FORMER_NAME.to_lowercase()) && name.ends_with(".exe")
}

/// Removes what a version has installed, with either name. Its settings stay.
pub fn remove(name: &'static str, program: &Path) -> Vec<String> {
    let places = match Places::of(name, program.into()) {
        Ok(places) => places,
        Err(why) => return vec![why],
    };
    let mut problems = places.remove();
    problems.extend(autostart::remove(RunKey::EveryLogin, name).err());
    problems
}

pub fn install(paths: &Paths, dry_run: bool) -> Outcome {
    let places = Places::real()?;
    if dry_run {
        return Ok(format!(
            "Dry run, nothing was changed. This would be added:\n{}",
            places.describe()
        ));
    }
    if SingleInstance::exists() {
        return Err(format!("{APP_NAME} is running. Close it with --quit first."));
    }
    paths.start_log("install");
    crash::install();
    places.write(paths)?;
    let mut installed = paths.clone();
    installed.program = places.program.clone();
    switching::follow(&installed)?;
    log::write("installed");
    Ok(format!(
        "{APP_NAME} is installed.\n{}\nIt has not been started. You find it in Start.",
        places.describe()
    ))
}

pub fn uninstall(paths: &Paths, dry_run: bool) -> Outcome {
    let places = Places::real()?;
    let settings = paths.data.display();
    if dry_run {
        let first = if switching::is_switched(paths) {
            switching::undo(paths, true)?
        } else {
            format!("Would close {APP_NAME} and show the Windows taskbar if it is hidden")
        };
        return Ok(format!(
            "{first}\nThen this would be removed:\n{}\nYour settings would stay in {settings}",
            places.describe()
        ));
    }
    paths.start_log("uninstall");
    crash::install();
    // The screen comes first: nothing is removed while something is hidden.
    if switching::is_switched(paths) {
        switching::undo(paths, false)?;
    } else {
        restore::close_running_copy(paths)?;
        if paths.saved_state(Mode::Full).exists() {
            restore::restore_now(paths)?;
        }
    }
    let problems = remove(APP_NAME, &places.program);
    update::forget_all(paths);
    if problems.is_empty() {
        return Ok(format!("{APP_NAME} is gone. Your settings are still in {settings}"));
    }
    Err(format!("Not everything could be removed:\n{}", problems.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_has_its_name() {
        assert_eq!(PROGRAM, concat!(env!("CARGO_BIN_NAME"), ".exe"));
        assert!(!is_former(Path::new(PROGRAM)));
        for old in [r"C:\p\tidebar.exe", r"C:\p\Tidebar (1).exe"] {
            assert!(is_former(Path::new(old)), "{old}");
        }
        assert!(!is_former(Path::new(r"C:\tidebar\cuttlebar.exe")));
        assert!(!is_former(Path::new(r"C:\p\tidebar.new")));
    }

    #[test]
    #[ignore = "lists a made-up app in the registry for a moment"]
    fn everything_that_is_installed_is_removed_again() {
        let folder = std::env::temp_dir().join(format!("bar-install-{}", std::process::id()));
        let places = Places {
            program: folder.join("programs").join("app.exe"),
            menu: folder.join("menu"),
            id: format!("bar-test-{}", std::process::id()),
            name: APP_NAME,
        };
        let paths = Paths::new(Some(folder.join("data"))).unwrap();
        places.write(&paths).unwrap();
        // Once more, like an update.
        places.write(&paths).unwrap();
        assert_eq!(fs::read_dir(&places.menu).unwrap().count(), 3);
        assert_eq!(fs::read_dir(folder.join("programs")).unwrap().count(), 1);
        assert_eq!(places.remove(), Vec::<String>::new());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir(&folder).unwrap();
    }
}
