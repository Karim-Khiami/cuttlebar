//! Where the app keeps its files.

use std::fs;
use std::path::{Path, PathBuf};

use bar_core::app::{self, APP_NAME, FORMER_NAME};
use bar_core::apps::{self, Pin};
use bar_core::cli::{Mode, command_line};
use bar_core::guard::GuardNote;
use bar_core::search::Usage;
use bar_core::settings::Settings;
use bar_core::switch::AutostartEntry;
use bar_platform::{files, log, pins};

/// Where the other shell keeps its dock, below `%APPDATA%`.
const OTHER_DOCK: &str = r"Shell\dock.txt";

#[derive(Clone)]
pub struct Paths {
    /// `APP_NAME`, or `FORMER_NAME` for an older version.
    pub name: &'static str,
    pub data: PathBuf,
    is_default: bool,
    pub program: PathBuf,
}

impl Paths {
    pub fn new(data_dir: Option<PathBuf>) -> Result<Self, String> {
        let is_default = data_dir.is_none();
        let data = match data_dir {
            Some(folder) => {
                let folder =
                    std::path::absolute(folder).map_err(|e| format!("data folder: {e}"))?;
                app::separate(&folder.to_string_lossy());
                folder
            }
            None => {
                PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?)
                    .join(APP_NAME)
            }
        };
        let program = std::env::current_exe().map_err(|e| format!("own path: {e}"))?;
        Ok(Self { name: APP_NAME, data, is_default, program })
    }

    /// Where a version with the former name keeps its files. A test copy has one
    /// folder for both.
    pub fn former(&self, program: PathBuf) -> Self {
        let data = match self.is_default {
            true => self.data.with_file_name(FORMER_NAME),
            false => self.data.clone(),
        };
        Self { name: FORMER_NAME, data, is_default: self.is_default, program }
    }

    /// The user's own folder, not one from `--data-dir`.
    pub fn is_default(&self) -> bool {
        self.is_default
    }

    /// The licences are inside the program. This is where they are put to be read.
    pub fn licences_file(&self) -> PathBuf {
        self.data.join("licences.txt")
    }

    /// The taskbar's original state. `--try` has its own file, which a restore
    /// never reads.
    pub fn saved_state(&self, mode: Mode) -> PathBuf {
        self.data.join(match mode {
            Mode::Full => "taskbar.toml",
            Mode::Try => "practice.toml",
        })
    }

    /// The user's file. Written once with the defaults, and never again.
    pub fn settings_file(&self) -> PathBuf {
        self.data.join("config.toml")
    }

    /// What the user has kept on the bar.
    pub fn pins_file(&self) -> PathBuf {
        self.data.join("pins.toml")
    }

    pub fn settings(&self) -> Settings {
        let Ok(text) = fs::read_to_string(self.settings_file()) else {
            return Settings::default();
        };
        let (settings, problems) = Settings::from_text(&text);
        for problem in problems {
            log::write(&format!("settings: {problem}"));
        }
        settings
    }

    /// The saved pins, or on the first start the ones from the other shell's
    /// dock. Only the user's own list is read there, nothing of the program.
    /// Without another shell, they are the ones of the Windows taskbar.
    pub fn pins(&self) -> Vec<Pin> {
        if let Ok(text) = fs::read_to_string(self.pins_file()) {
            return apps::pins_from_text(&text).unwrap_or_else(|why| {
                log::write(&format!("pins: {why}"));
                Vec::new()
            });
        }
        let dock = std::env::var_os("APPDATA").map(|f| PathBuf::from(f).join(OTHER_DOCK));
        let text = dock.and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        let pins = apps::pins_from_other_shell(&text);
        if pins.is_empty() { pins::of_windows() } else { pins }
    }

    /// How often each entry was opened through Start.
    pub fn usage_file(&self) -> PathBuf {
        self.data.join("usage.toml")
    }

    /// A plain text file, so the note can also be read without this app.
    pub fn note_file(&self) -> PathBuf {
        self.data.join("note.txt")
    }

    pub fn note(&self) -> String {
        fs::read_to_string(self.note_file()).unwrap_or_default()
    }

    pub fn usage(&self) -> Usage {
        fs::read_to_string(self.usage_file()).map(|t| Usage::from_text(&t)).unwrap_or_default()
    }

    pub fn guard_note(&self) -> PathBuf {
        self.data.join("guard.toml")
    }

    pub fn switch_record(&self) -> PathBuf {
        self.data.join("switch.toml")
    }

    pub fn start_log(&self, role: &'static str) {
        log::start(&self.data.join("logs"), role);
    }

    /// Adds `--data-dir` when a folder was given, so that every process we
    /// start uses the same one.
    pub fn arguments(&self, args: &[&str]) -> Vec<String> {
        let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        if !self.is_default {
            all.extend(["--data-dir".into(), self.data.to_string_lossy().into_owned()]);
        }
        all
    }

    /// An entry for the registry's login keys.
    pub fn login_entry(&self, name: &str, args: &[&str]) -> AutostartEntry {
        AutostartEntry {
            name: name.into(),
            value: command_line(&self.program.to_string_lossy(), &self.arguments(args)),
            expand: false,
        }
    }

    pub fn write_guard_note(&self, note: &GuardNote) -> Result<(), String> {
        files::write_safely(&self.guard_note(), &note.to_text())
    }

    pub fn read_guard_note(&self) -> Option<GuardNote> {
        GuardNote::from_text(&fs::read_to_string(self.guard_note()).ok()?)
    }
}

/// Deletes a file. One that is already gone is fine.
pub fn forget(path: &Path) {
    if let Err(e) = fs::remove_file(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        log::write(&format!("deleting {}: {e}", path.display()));
    }
}
