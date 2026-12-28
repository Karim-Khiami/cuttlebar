//! Which windows belong to which app, and what a click on an app does.

use serde::{Deserialize, Serialize};

use crate::frame::ImageId;
use crate::layout::PixelRect;

/// What Windows tells us about a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub handle: isize,
    pub title: String,
    /// The id that the app gave itself, if it did.
    pub app_id: Option<String>,
    /// Full path of the program.
    pub exe: String,
    pub minimized: bool,
    /// Where it is, if it is maximized.
    pub full: Option<PixelRect>,
    /// The app asks for attention by flashing.
    pub calling: bool,
}

/// An app that stays on the bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub name: String,
    /// What gets opened: a shortcut, a program, or `shell:AppsFolder\...`.
    pub open: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct PinFile {
    #[serde(default)]
    pin: Vec<Pin>,
}

pub fn pins_from_text(text: &str) -> Result<Vec<Pin>, String> {
    toml::from_str::<PinFile>(text).map(|f| f.pin).map_err(|e| e.to_string())
}

pub fn pins_to_text(pins: &[Pin]) -> String {
    toml::to_string(&PinFile { pin: pins.to_vec() }).expect("pins are plain text")
}

/// The pins of the other shell. Each line has an id, a shortcut, a name and a
/// program, separated by tabs.
pub fn pins_from_other_shell(text: &str) -> Vec<Pin> {
    let line = |line: &str| {
        let mut parts = line.trim_start_matches('\u{FEFF}').split('\t').map(str::trim);
        let (id, open, name) = (parts.next()?, parts.next()?, parts.next()?);
        let exe = parts.next().filter(|e| !e.is_empty()).map(String::from);
        let app_id = id.strip_prefix("aumid:").map(String::from);
        let good = !open.is_empty() && !name.is_empty();
        good.then(|| Pin { name: name.into(), open: open.into(), app_id, exe })
    };
    text.lines().filter_map(line).collect()
}

/// Takes the list apart in which Windows keeps what is pinned to its taskbar.
/// Each entry has a zero, its length in four bytes and a path that only the shell
/// of Windows understands. A byte of 255 ends the list.
///
/// Microsoft doesn't describe this list, so it may change. Anything unexpected
/// ends the reading, because a broken path could crash the shell code.
pub fn windows_pins(list: &[u8]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    let mut rest = list;
    while let [0, a, b, c, d, more @ ..] = rest {
        let length = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        let Some((path, next)) = more.split_at_checked(length) else { break };
        if !is_shell_path(path) {
            break;
        }
        found.push(path);
        rest = next;
    }
    found
}

/// Parts that begin with their own length in two bytes, and a zero at the end.
fn is_shell_path(path: &[u8]) -> bool {
    let mut rest = path;
    let mut parts = 0;
    while let [a, b, ..] = rest {
        match u16::from_le_bytes([*a, *b]) as usize {
            0 => return parts > 0 && rest.len() == 2,
            1 => return false,
            length if length > rest.len() => return false,
            length => rest = &rest[length..],
        }
        parts += 1;
    }
    false
}

/// The same app, whether it is known by its own id or by its program.
fn same_app(a: (Option<&str>, Option<&str>), b: (Option<&str>, Option<&str>)) -> bool {
    match (a.0, b.0) {
        // Two web apps share the browser's program but have their own ids.
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => matches!((a.1, b.1), (Some(a), Some(b))
            if a.eq_ignore_ascii_case(b) || updates(a, b) || updates(b, a)),
    }
}

/// Some apps (Discord is one) are pinned through an `Update.exe` that starts
/// the real program from a folder next to it, `app-1.2.3\App.exe`.
fn updates(updater: &str, program: &str) -> bool {
    let (updater, program) = (updater.to_lowercase(), program.to_lowercase());
    updater
        .strip_suffix("update.exe")
        .is_some_and(|folder| program.strip_prefix(folder).is_some_and(|p| p.starts_with("app-")))
}

/// One icon on the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Stays the same while the app is pinned or open.
    pub id: u64,
    pub name: String,
    pub pin: Option<Pin>,
    pub app_id: Option<String>,
    pub exe: Option<String>,
    /// The one used last comes first.
    pub windows: Vec<WindowInfo>,
    /// Missing until the icon has been loaded.
    pub image: Option<ImageId>,
    /// Somebody is looking for the icon already.
    pub asked: bool,
}

impl App {
    /// What to start when the app isn't open yet, or for one more window.
    pub fn target(&self) -> Option<String> {
        match (&self.pin, &self.app_id, &self.exe) {
            (Some(pin), ..) => Some(pin.open.clone()),
            // Apps from the Store can't be started through their program.
            (None, Some(id), _) if id.contains('!') => Some(format!("shell:AppsFolder\\{id}")),
            (None, _, exe) => exe.clone(),
        }
    }

    /// The program's file, unless it is an app from the Store. Those are in a
    /// folder that only Windows may open.
    pub fn program(&self) -> Option<&str> {
        let store = self.app_id.as_ref().is_some_and(|id| id.contains('!'));
        self.exe.as_deref().filter(|exe| !store && exe.to_lowercase().ends_with(".exe"))
    }

    /// What to write down when the user wants to keep this app on the bar.
    pub fn to_pin(&self) -> Option<Pin> {
        Some(Pin {
            name: self.name.clone(),
            open: self.target()?,
            app_id: self.app_id.clone(),
            exe: self.exe.clone(),
        })
    }

    pub fn is_calling(&self) -> bool {
        self.windows.iter().any(|w| w.calling)
    }
}

/// Keeps the apps in a stable order: pins first, then the others in the order in
/// which they were opened.
#[derive(Debug, Default)]
pub struct Apps {
    pub list: Vec<App>,
    next_id: u64,
}

impl Apps {
    /// `windows` has the one used last first.
    pub fn update(&mut self, pins: &[Pin], windows: Vec<WindowInfo>) {
        let mut old = std::mem::take(&mut self.list);
        let mut take_old = |app_id: Option<&str>, exe: Option<&str>| {
            let found = old
                .iter()
                .position(|a| same_app((a.app_id.as_deref(), a.exe.as_deref()), (app_id, exe)))?;
            Some(old.remove(found))
        };
        for pin in pins {
            let known = take_old(pin.app_id.as_deref(), pin.exe.as_deref());
            let (id, image, asked) = known.map(|a| (a.id, a.image, a.asked)).unwrap_or_else(|| {
                self.next_id += 1;
                (self.next_id, None, false)
            });
            self.list.push(App {
                id,
                name: pin.name.clone(),
                app_id: pin.app_id.clone(),
                exe: pin.exe.clone(),
                pin: Some(pin.clone()),
                windows: vec![],
                image,
                asked,
            });
        }
        // What was open before keeps its place.
        self.list.extend(old.into_iter().map(|a| App { windows: vec![], pin: None, ..a }));
        for window in windows {
            let key = (window.app_id.as_deref(), Some(window.exe.as_str()));
            let found = self
                .list
                .iter_mut()
                .find(|a| same_app((a.app_id.as_deref(), a.exe.as_deref()), key));
            match found {
                Some(app) => app.windows.push(window),
                None => {
                    self.next_id += 1;
                    self.list.push(App {
                        id: self.next_id,
                        name: name_of(&window),
                        app_id: window.app_id.clone(),
                        exe: Some(window.exe.clone()),
                        pin: None,
                        windows: vec![window],
                        image: None,
                        asked: false,
                    });
                }
            }
        }
        self.list.retain(|a| a.pin.is_some() || !a.windows.is_empty());
    }

    pub fn get(&self, id: u64) -> Option<&App> {
        self.list.iter().find(|a| a.id == id)
    }
}

/// Until a better name is known: the program's file name, and for apps that all
/// run in the same system program the window's title.
fn name_of(window: &WindowInfo) -> String {
    let file = window.exe.rsplit('\\').next().unwrap_or_default();
    let stem = file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file);
    if stem.is_empty() || stem.eq_ignore_ascii_case("ApplicationFrameHost") {
        return window.title.clone();
    }
    let mut letters = stem.chars();
    letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickAction {
    Start(String),
    Focus(isize),
    Minimize(isize),
    Nothing,
}

/// A click on an app, while `active` is the window in front.
pub fn click(app: &App, active: isize) -> ClickAction {
    match app.windows.as_slice() {
        [] => app.target().map_or(ClickAction::Nothing, ClickAction::Start),
        [only] if only.handle == active && !only.minimized => ClickAction::Minimize(only.handle),
        // With several windows, each click brings the one that was used longest ago.
        [.., last] if app.windows.iter().any(|w| w.handle == active) => {
            ClickAction::Focus(last.handle)
        }
        [first, ..] => ClickAction::Focus(first.handle),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(handle: isize, app_id: Option<&str>, exe: &str) -> WindowInfo {
        WindowInfo {
            handle,
            title: format!("window {handle}"),
            app_id: app_id.map(String::from),
            exe: exe.into(),
            minimized: false,
            full: None,
            calling: false,
        }
    }

    fn pin(name: &str, app_id: Option<&str>, exe: Option<&str>) -> Pin {
        Pin {
            name: name.into(),
            open: format!("{name}.lnk"),
            app_id: app_id.map(String::from),
            exe: exe.map(String::from),
        }
    }

    #[test]
    fn the_pins_of_windows_are_read_only_as_long_as_they_make_sense() {
        // Two parts, with one byte and two bytes in them.
        let path: &[u8] = &[3, 0, 7, 4, 0, 8, 9, 0, 0];
        let entry = |path: &[u8]| [&[0][..], &(path.len() as u32).to_le_bytes(), path].concat();
        let list = [entry(path), entry(path), vec![255]].concat();
        assert_eq!(windows_pins(&list), [path, path]);
        assert!(windows_pins(&[]).is_empty() && windows_pins(&[255]).is_empty());
        // Cut off anywhere, only whole entries count.
        for length in 0..list.len() {
            let whole = length / entry(path).len();
            assert_eq!(windows_pins(&list[..length]).len(), whole, "{length}");
        }
        let wrong: [&[u8]; 6] =
            [&[], &[0, 0], &[1, 0, 0, 0], &[9, 0, 7, 0, 0], &[3, 0, 7], &[3, 0, 7, 0, 0, 1]];
        for path in wrong {
            assert!(windows_pins(&entry(path)).is_empty(), "{path:?}");
        }
    }

    #[test]
    fn windows_join_their_pin_and_others_follow() {
        let pins = [
            pin("Chat", Some("com.chat"), Some(r"c:\update.exe")),
            pin("Web", None, Some(r"C:\WEB.exe")),
        ];
        let mut apps = Apps::default();
        apps.update(
            &pins,
            vec![
                window(1, None, r"c:\web.exe"),
                window(2, Some("COM.Chat"), r"c:\chat.exe"),
                window(3, None, r"c:\note.exe"),
                window(4, None, r"c:\web.exe"),
            ],
        );
        let seen: Vec<_> = apps
            .list
            .iter()
            .map(|a| (a.name.as_str(), a.windows.iter().map(|w| w.handle).collect::<Vec<_>>()))
            .collect();
        assert_eq!(seen, [("Chat", vec![2]), ("Web", vec![1, 4]), ("Note", vec![3])]);
    }

    #[test]
    fn an_updater_and_its_program_are_one_app() {
        let mut apps = Apps::default();
        let pins = [pin("Chat", Some("com.chat"), Some(r"c:\users\k\chat\update.exe"))];
        apps.update(&pins, vec![window(1, None, r"C:\Users\K\Chat\app-1.0.9\Chat.exe")]);
        assert_eq!(apps.list.len(), 1);
        apps.update(&pins, vec![window(1, None, r"C:\Users\K\Other\app-1.0.9\Chat.exe")]);
        assert_eq!(apps.list.len(), 2);
    }

    #[test]
    fn a_web_app_is_not_the_browser() {
        let mut apps = Apps::default();
        let pins = [pin("Browser", Some("Browser"), Some(r"c:\b.exe"))];
        apps.update(&pins, vec![window(1, Some("Browser.app.mail"), r"c:\b.exe")]);
        assert_eq!(apps.list.len(), 2);
        assert!(apps.list[0].windows.is_empty());
    }

    #[test]
    fn ids_and_order_survive_every_update() {
        let mut apps = Apps::default();
        let (a, b) = (window(1, None, r"c:\a.exe"), window(2, None, r"c:\b.exe"));
        apps.update(&[], vec![a.clone(), b.clone()]);
        let before: Vec<_> = apps.list.iter().map(|a| a.id).collect();
        apps.update(&[], vec![b.clone(), a.clone()]);
        assert_eq!(before, apps.list.iter().map(|a| a.id).collect::<Vec<_>>());
        // Pinning moves an app to the front, but it stays the same icon.
        apps.update(&[pin("b", None, Some(r"c:\b.exe"))], vec![a]);
        assert_eq!(apps.list[0].id, before[1]);
        assert_eq!(apps.list[0].windows, []);
        apps.update(&[], vec![]);
        assert!(apps.list.is_empty());
    }

    #[test]
    fn clicks() {
        let mut apps = Apps::default();
        let pins = [pin("a", None, Some(r"c:\a.exe")), pin("idle", None, Some(r"c:\idle.exe"))];
        apps.update(
            &pins,
            vec![
                window(1, None, r"c:\a.exe"),
                window(2, None, r"c:\a.exe"),
                window(3, None, r"c:\b.exe"),
            ],
        );
        let [a, idle, b] = apps.list.as_slice() else { panic!() };
        assert_eq!(click(idle, 0), ClickAction::Start("idle.lnk".into()));
        assert_eq!(click(b, 1), ClickAction::Focus(3));
        assert_eq!(click(b, 3), ClickAction::Minimize(3));
        assert_eq!(click(a, 3), ClickAction::Focus(1));
        assert_eq!(click(a, 1), ClickAction::Focus(2));
    }

    #[test]
    fn a_minimized_window_comes_back() {
        let mut only = window(1, None, r"c:\a.exe");
        only.minimized = true;
        let mut apps = Apps::default();
        apps.update(&[], vec![only]);
        assert_eq!(click(&apps.list[0], 1), ClickAction::Focus(1));
    }

    #[test]
    fn store_apps_are_started_by_their_id() {
        let mut apps = Apps::default();
        let store =
            window(1, Some("Mail_8wek!App"), r"C:\Windows\System32\ApplicationFrameHost.exe");
        apps.update(&[], vec![store]);
        assert_eq!(apps.list[0].name, "window 1");
        assert_eq!(apps.list[0].target().unwrap(), r"shell:AppsFolder\Mail_8wek!App");
    }

    #[test]
    fn pin_files() {
        let pins = vec![pin("Chat \"x\"", Some("id"), None), pin("Web", None, Some(r"c:\w.exe"))];
        assert_eq!(pins_from_text(&pins_to_text(&pins)).unwrap(), pins);
        assert!(pins_from_text("[[pin]]\nname = 3").is_err());
        let other = "\u{FEFF}aumid:com.chat\tC:\\x\\Chat.lnk\tChat\tc:\\update.exe\n\
                     c:\\s.exe\tC:\\x\\S.lnk\tMusic\tc:\\s.exe\textra\n\nbroken line";
        let read = pins_from_other_shell(other);
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].app_id.as_deref(), Some("com.chat"));
        assert_eq!((read[1].app_id.as_deref(), read[1].exe.as_deref()), (None, Some("c:\\s.exe")));
    }
}
