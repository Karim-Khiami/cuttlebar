//! `--install` and `--uninstall`. Everything goes into places that belong to
//! the user, so no administrator rights are needed.

use std::fs;
use std::path::{Path, PathBuf};

use bar_core::app::APP_NAME;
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
}

impl Places {
    fn real(paths: &Paths) -> Result<Self, String> {
        let file = paths.program.file_name().ok_or("the program has no name")?;
        Ok(Self {
            program: shortcut::programs()?.join(APP_NAME).join(file),
            menu: shortcut::start_menu()?.join(APP_NAME),
            id: APP_NAME.into(),
        })
    }

    /// Name, arguments and description of every shortcut.
    fn shortcuts() -> [(String, &'static [&'static str], String); 3] {
        [
            (
                APP_NAME.into(),
                &["--start", "--i-am-supervised"],
                format!("Puts {APP_NAME} in the place of the Windows taskbar"),
            ),
            (
                format!("{APP_NAME} beside the taskbar"),
                &["--try"],
                format!("{APP_NAME} for a look, without hiding anything"),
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
        for (name, args, description) in Self::shortcuts() {
            let args = join_arguments(&paths.arguments(args));
            let file = self.menu.join(format!("{name}.lnk"));
            shortcut::create(&file, &self.program, &args, &description)?;
        }
        let program = self.program.to_string_lossy();
        let size = fs::metadata(&self.program).map(|m| m.len() / 1024).unwrap_or(0);
        let text = |text: &str| Value::Text(text.into());
        let remove = command_line(&program, &paths.arguments(&["--uninstall"]));
        let values = [
            ("DisplayName", text(APP_NAME)),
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
        for (name, _, _) in Self::shortcuts() {
            gone(&self.menu.join(format!("{name}.lnk")), &mut problems);
        }
        // Only an empty folder is removed, here and below.
        let _ = fs::remove_dir(&self.menu);
        problems.extend(registry::unlist_app(&self.id).err());
        if self.program.exists() && fs::remove_file(&self.program).is_err() {
            // Windows doesn't delete a program that runs, but it lets us move it.
            let name = format!("{APP_NAME}-removed-{}.exe", std::process::id());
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
        let names = Self::shortcuts().map(|(name, ..)| format!("\"{name}\"")).join(", ");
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
pub fn installed_program(paths: &Paths) -> Result<PathBuf, String> {
    Places::real(paths).map(|places| places.program)
}

pub fn install(paths: &Paths, dry_run: bool) -> Outcome {
    let places = Places::real(paths)?;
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
    let places = Places::real(paths)?;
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
    let mut problems = places.remove();
    update::forget_all(paths);
    problems.extend(autostart::remove(RunKey::EveryLogin, APP_NAME).err());
    if problems.is_empty() {
        return Ok(format!("{APP_NAME} is gone. Your settings are still in {settings}"));
    }
    Err(format!("Not everything could be removed:\n{}", problems.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "lists a made-up app in the registry for a moment"]
    fn everything_that_is_installed_is_removed_again() {
        let folder = std::env::temp_dir().join(format!("bar-install-{}", std::process::id()));
        let places = Places {
            program: folder.join("programs").join("app.exe"),
            menu: folder.join("menu"),
            id: format!("bar-test-{}", std::process::id()),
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
