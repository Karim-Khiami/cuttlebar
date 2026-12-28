//! Which windows belong to which app, and what a click on an app does.

use serde::{Deserialize, Serialize};

use crate::day::News;
use crate::frame::ImageId;
use crate::layout::PixelRect;
use crate::search::APPS;

/// How an app wants to be started again. A window can say that itself: a browser
/// has another command and another name for each profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relaunch {
    /// The program, and what it is started with.
    pub command: String,
    pub name: String,
    /// A file and the number of an icon in it, such as `C:\\b.exe,0`.
    pub icon: Option<String>,
}

impl Relaunch {
    pub fn launch(&self) -> Option<Launch> {
        let line = self.command.trim();
        let (open, args) = match line.strip_prefix('"') {
            Some(line) => line.split_once('"')?,
            // Without quotes, the program's path can still have spaces in it.
            None => {
                let ends = |end: &usize| matches!(line[*end..].chars().next(), None | Some(' '));
                let exe = line.to_ascii_lowercase().find(".exe").map(|at| at + 4).filter(ends);
                line.split_at(exe.or_else(|| line.find(' ')).unwrap_or(line.len()))
            }
        };
        let (open, args) = (open.trim().to_string(), args.trim().to_string());
        (!open.is_empty()).then_some(Launch { open, args })
    }
}

/// Something to open: a file, a program or `shell:AppsFolder\...`, and what a
/// program is started with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    pub open: String,
    pub args: String,
}

impl<T: Into<String>> From<T> for Launch {
    fn from(open: T) -> Self {
        Self { open: open.into(), args: String::new() }
    }
}

/// The browsers that are built on Chromium have one window id and one command for
/// each profile. A web app has a profile too, but it is an app of its own.
pub fn names_a_profile(args: &str) -> bool {
    args.contains("--profile-directory=") && !args.contains("--app-id=")
}

/// What Windows tells us about a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub handle: isize,
    pub title: String,
    /// The id that the app gave itself, if it did.
    pub app_id: Option<String>,
    pub relaunch: Option<Relaunch>,
    /// Full path of the program.
    pub exe: String,
    pub minimized: bool,
    /// Where it is, if it is maximized.
    pub full: Option<PixelRect>,
    /// The app asks for attention by flashing.
    pub calling: bool,
}

/// An app that stays on the bar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pin {
    pub name: String,
    /// What gets opened: a shortcut, a program, or `shell:AppsFolder\...`.
    pub open: String,
    /// What a program is started with, such as the profile of a browser.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// The icon, if it isn't the one of the program: a shortcut, or a file and
    /// the number of an icon in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The apps in a folder. The folder itself opens nothing. This has to be the
    /// last part, because in the file it is a list of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inside: Vec<Pin>,
}

impl Pin {
    pub fn folder(name: &str, inside: Vec<Pin>) -> Self {
        Self { name: name.into(), inside, ..Self::default() }
    }

    pub fn is_folder(&self) -> bool {
        !self.inside.is_empty()
    }

    /// The app itself, or the ones in the folder.
    fn apps(&self) -> &[Pin] {
        if self.is_folder() { &self.inside } else { std::slice::from_ref(self) }
    }

    fn is_app(&self, other: &Pin) -> bool {
        let key = |pin: &Pin| (pin.app_id.clone(), pin.exe.clone());
        let (a, b) = (key(self), key(other));
        same_app((a.0.as_deref(), a.1.as_deref()), (b.0.as_deref(), b.1.as_deref()))
    }
}

/// All apps on the bar, also the ones in folders.
pub fn pinned_apps(pins: &[Pin]) -> impl Iterator<Item = &Pin> {
    pins.iter().flat_map(Pin::apps)
}

/// Writes `new` in the place of `old`, also in a folder.
pub fn replace_pin(pins: &mut [Pin], old: &Pin, new: &Pin) {
    for pin in pins {
        if pin == old {
            pin.clone_from(new);
        } else {
            replace_pin(&mut pin.inside, old, new);
        }
    }
}

/// Moves an app into this folder, or out of the one that it is in: to the place
/// right after the folder.
pub fn move_pin(pins: &mut Vec<Pin>, app: &Pin, folder: Option<&Pin>) {
    let is_in = |pin: &Pin| pin.is_folder() && pin.inside.contains(app);
    match folder {
        Some(folder) => {
            if is_in(folder) || !pins.contains(folder) {
                return;
            }
            // Can't change the folder that is meant, because the app isn't in it.
            unpin(pins, |pin| pin == app);
            let Some(folder) = pins.iter_mut().find(|pin| *pin == folder) else { return };
            folder.inside.push(app.clone());
        }
        None => {
            let Some(place) = pins.iter().position(is_in) else { return };
            pins.insert(place + 1, app.clone());
            pins[place].inside.retain(|pin| pin != app);
            if !pins[place].is_folder() {
                pins.remove(place);
            }
        }
    }
}

/// Puts an app into a folder of its own, at the same place.
pub fn wrap_pin(pins: &mut [Pin], app: &Pin) {
    let taken = |name: &str| pins.iter().any(|pin| pin.is_folder() && pin.name == name);
    let names = (1..).map(|n| if n == 1 { "Folder".into() } else { format!("Folder {n}") });
    let name: String = names.into_iter().find(|name: &String| !taken(name)).unwrap_or_default();
    if let Some(pin) = pins.iter_mut().find(|pin| *pin == app && !pin.is_folder()) {
        *pin = Pin::folder(&name, vec![pin.clone()]);
    }
}

/// The apps of a folder take its place on the bar.
pub fn unwrap_pin(pins: &mut Vec<Pin>, folder: &Pin) {
    if let Some(place) = pins.iter().position(|pin| pin == folder && pin.is_folder()) {
        let inside = std::mem::take(&mut pins[place].inside);
        pins.splice(place..=place, inside);
    }
}

/// Takes apps off the bar, also out of folders. An empty folder goes too.
pub fn unpin(pins: &mut Vec<Pin>, gone: impl Fn(&Pin) -> bool) {
    pins.retain_mut(|pin| {
        if !pin.is_folder() {
            return !gone(pin);
        }
        pin.inside.retain(|pin| !gone(pin));
        pin.is_folder()
    });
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
        good.then(|| Pin { name: name.into(), open: open.into(), app_id, exe, ..Pin::default() })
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

/// The program of a window or a sound belongs to an app that is known by `exe`.
pub fn is_program_of(exe: &str, program: &str) -> bool {
    exe.eq_ignore_ascii_case(program) || updates(exe, program)
}

/// How a browser opens a window that keeps no history.
fn private_switch(exe: &str) -> Option<&'static str> {
    let name = exe.rsplit('\\').next().unwrap_or_default().to_lowercase();
    Some(match name.as_str() {
        "chrome.exe" | "brave.exe" | "vivaldi.exe" | "chromium.exe" => "--incognito",
        "msedge.exe" => "--inprivate",
        "firefox.exe" | "librewolf.exe" => "-private-window",
        "opera.exe" => "--private",
        _ => return None,
    })
}

/// The number in a title like "(3) Discord" or "Telegram (3)". At the end it only
/// counts behind the app's name, because "Photos (2)" can be a folder.
fn unread_in(title: &str, app: &str) -> u32 {
    let title = title.trim();
    let number = |text: &str| {
        let digits = text.strip_suffix('+').unwrap_or(text);
        let good = !digits.is_empty() && digits.len() < 5;
        digits.parse().ok().filter(|_| good && digits.bytes().all(|b| b.is_ascii_digit()))
    };
    let first = title.strip_prefix('(').and_then(|t| t.split_once(") "));
    let last = title.strip_suffix(')').and_then(|t| t.rsplit_once(" ("));
    let last = last.filter(|(name, _)| name.eq_ignore_ascii_case(app));
    first.and_then(|(n, _)| number(n)).or_else(|| number(last?.1)).unwrap_or(0)
}

/// What a folder shows of the apps in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inside {
    /// The first four icons. `None` until one is loaded.
    pub images: Vec<Option<ImageId>>,
    pub open: bool,
    pub active: bool,
    pub calling: bool,
}

/// One icon on the bar, or in a folder there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
    /// The folder that it is in.
    pub folder: Option<u64>,
    /// Set for a folder.
    pub inside: Option<Inside>,
    /// How many messages wait there, as far as anybody can tell.
    pub unread: u32,
}

impl App {
    /// What to start when the app isn't open yet, or for one more window.
    pub fn target(&self) -> Option<Launch> {
        match (&self.pin, &self.app_id, &self.exe) {
            (Some(pin), ..) if pin.is_folder() => None,
            (Some(pin), ..) => Some(Launch { open: pin.open.clone(), args: pin.args.clone() }),
            // Apps from the Store can't be started through their program.
            (None, Some(id), _) if id.contains('!') => {
                Some(format!("shell:AppsFolder\\{id}").into())
            }
            (None, _, exe) => {
                let own = self.relaunch().and_then(Relaunch::launch);
                own.or_else(|| exe.clone().map(Launch::from))
            }
        }
    }

    /// What its windows say about starting it again.
    pub fn relaunch(&self) -> Option<&Relaunch> {
        self.windows.iter().find_map(|w| w.relaunch.as_ref())
    }

    /// A picture that the user or the app has chosen for it.
    pub fn icon(&self) -> Option<&str> {
        match &self.pin {
            Some(pin) => pin.icon.as_deref(),
            None => self.relaunch()?.icon.as_deref(),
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
        let Launch { open, args } = self.target()?;
        let (name, icon) = (self.name.clone(), self.icon().map(String::from));
        let (app_id, exe) = (self.app_id.clone(), self.exe.clone());
        Some(Pin { name, open, args, app_id, exe, icon, inside: vec![] })
    }

    /// A window of a browser that keeps no history, in the same profile.
    pub fn private_window(&self) -> Option<Launch> {
        let exe = self.program()?;
        let switch = private_switch(exe)?;
        let own = self.target().map(|t| t.args).unwrap_or_default();
        // A web app has no window of this kind.
        let args = match own.as_str() {
            args if args.contains("--app") => return None,
            args if names_a_profile(args) => format!("{args} {switch}"),
            _ => switch.into(),
        };
        Some(Launch { open: exe.into(), args })
    }

    pub fn can_open_files(&self) -> bool {
        self.program().is_some()
    }

    /// Opens these files with the app.
    pub fn open_with(&self, files: &[String]) -> Option<Launch> {
        // The real program is better than one that only looks for updates.
        let open = self.windows.first().map(|w| w.exe.as_str());
        let program = self.program()?;
        let open = open.filter(|exe| is_program_of(program, exe)).unwrap_or(program);
        let quoted = files.iter().map(|file| {
            // A backslash before the last quote would hide the quote.
            let end = if file.ends_with('\\') { "\\" } else { "" };
            format!("\"{file}{end}\"")
        });
        let args = quoted.collect::<Vec<_>>().join(" ");
        // Windows takes at most 32,767 letters.
        (!files.is_empty() && args.len() < 30_000).then(|| Launch { open: open.into(), args })
    }

    /// The programs that its sound can come from.
    pub fn programs(&self) -> Vec<String> {
        let mut all: Vec<String> = self.windows.iter().map(|w| w.exe.clone()).collect();
        all.extend(self.exe.clone());
        all.dedup();
        all
    }

    /// What its windows say in their titles. A page in a browser can have any
    /// title, so only web apps count there.
    pub fn unread_in_titles(&self) -> u32 {
        let web_app =
            |w: &WindowInfo| w.relaunch.as_ref().is_some_and(|r| r.command.contains("--app-id="));
        let counts = |w: &&WindowInfo| private_switch(&w.exe).is_none() || web_app(w);
        let windows = self.windows.iter().filter(counts);
        windows.map(|w| unread_in(&w.title, &self.name)).max().unwrap_or(0)
    }

    /// This notification comes from the app.
    pub fn is_told_by(&self, news: &News) -> bool {
        let id = news.open.as_deref().and_then(|open| open.strip_prefix(APPS));
        id.is_some_and(|id| self.app_id.as_deref() == Some(id)) || news.app == self.name
    }

    pub fn is_folder(&self) -> bool {
        self.inside.is_some()
    }

    pub fn is_open(&self) -> bool {
        !self.windows.is_empty() || self.inside.as_ref().is_some_and(|i| i.open)
    }

    /// `window` is the one in front.
    pub fn is_active(&self, window: isize) -> bool {
        self.windows.iter().any(|w| w.handle == window && !w.minimized)
            || self.inside.as_ref().is_some_and(|i| i.active)
    }

    /// A pin for any profile of a browser, while a window of a certain profile is
    /// open: the pin that always opens this one.
    pub fn pin_with_profile(&self) -> Option<Pin> {
        let pin = self.pin.as_ref().filter(|pin| !names_a_profile(&pin.args))?;
        let relaunch = self.relaunch()?;
        let Launch { open, args } = relaunch.launch().filter(|l| names_a_profile(&l.args))?;
        let (name, icon) = (relaunch.name.clone(), relaunch.icon.clone());
        Some(Pin { name, open, args, icon, ..pin.clone() })
    }

    pub fn is_calling(&self) -> bool {
        self.windows.iter().any(|w| w.calling) || self.inside.as_ref().is_some_and(|i| i.calling)
    }
}

/// Keeps the apps in a stable order: pins first, then the others in the order in
/// which they were opened, and at the end the ones in folders.
#[derive(Debug, Default)]
pub struct Apps {
    pub list: Vec<App>,
    next_id: u64,
}

impl Apps {
    /// `windows` has the one used last first.
    pub fn update(&mut self, pins: &[Pin], windows: Vec<WindowInfo>) {
        let mut old = std::mem::take(&mut self.list);
        let mut take_old = |pin: &Pin| {
            let found = if pin.is_folder() {
                let folder = |a: &App| a.pin.clone().filter(Pin::is_folder);
                // After a new name, it is the one with the same apps in it.
                let shares =
                    |old: &Pin| old.inside.iter().any(|a| pin.inside.iter().any(|b| a.is_app(b)));
                let named = old.iter().position(|a| folder(a).is_some_and(|f| f.name == pin.name));
                named.or_else(|| old.iter().position(|a| folder(a).is_some_and(|f| shares(&f))))?
            } else {
                let key = (pin.app_id.as_deref(), pin.exe.as_deref());
                old.iter().position(|a| same_app((a.app_id.as_deref(), a.exe.as_deref()), key))?
            };
            Some(old.remove(found))
        };
        let mut in_folders = Vec::new();
        let mut keep = |pin: &Pin, folder: Option<u64>| {
            let known = take_old(pin);
            let (id, image, asked) = known.map(|a| (a.id, a.image, a.asked)).unwrap_or_else(|| {
                self.next_id += 1;
                (self.next_id, None, false)
            });
            App {
                id,
                name: pin.name.clone(),
                app_id: pin.app_id.clone(),
                exe: pin.exe.clone(),
                pin: Some(pin.clone()),
                image,
                asked,
                folder,
                inside: pin.is_folder().then(Inside::default),
                ..App::default()
            }
        };
        for pin in pins {
            let app = keep(pin, None);
            in_folders.extend(pin.inside.iter().map(|pin| keep(pin, Some(app.id))));
            self.list.push(app);
        }
        // What was open before keeps its place.
        let old = old.into_iter().filter(|a| !a.is_folder());
        let closed = |a| App { windows: vec![], pin: None, folder: None, ..a };
        self.list.extend(old.map(closed));
        // Found before the open apps, but moved behind them at the end.
        self.list.extend(in_folders);
        for window in windows {
            let key = (window.app_id.as_deref(), Some(window.exe.as_str()));
            let found = self
                .list
                .iter_mut()
                .find(|a| same_app((a.app_id.as_deref(), a.exe.as_deref()), key));
            match found {
                Some(app) => {
                    // Some windows tell their app's name a moment after they open.
                    if let (None, Some(own)) = (&app.pin, &window.relaunch) {
                        app.name.clone_from(&own.name);
                    }
                    app.windows.push(window);
                }
                None => {
                    self.next_id += 1;
                    self.list.push(App {
                        id: self.next_id,
                        name: name_of(&window),
                        app_id: window.app_id.clone(),
                        exe: Some(window.exe.clone()),
                        windows: vec![window],
                        ..App::default()
                    });
                }
            }
        }
        self.list.retain(|a| a.pin.is_some() || !a.windows.is_empty());
        self.list.sort_by_key(|a| a.folder.is_some());
        self.look_into_folders(0);
    }

    /// What has an icon of its own on the bar.
    pub fn on_bar(&self) -> &[App] {
        let end = self.list.iter().position(|a| a.folder.is_some()).unwrap_or(self.list.len());
        &self.list[..end]
    }

    /// The apps in this folder.
    pub fn in_folder(&self, folder: u64) -> impl Iterator<Item = &App> {
        self.list.iter().filter(move |a| a.folder == Some(folder))
    }

    /// The icon on the bar behind which this app is.
    pub fn place_of(&self, app: u64) -> u64 {
        self.get(app).and_then(|a| a.folder).unwrap_or(app)
    }

    /// Brings what folders show up to date. `window` is the one in front.
    pub fn look_into_folders(&mut self, window: isize) {
        for index in 0..self.list.len() {
            if !self.list[index].is_folder() {
                continue;
            }
            let id = self.list[index].id;
            let inside = Inside {
                images: self.in_folder(id).take(4).map(|a| a.image).collect(),
                open: self.in_folder(id).any(App::is_open),
                active: self.in_folder(id).any(|a| a.is_active(window)),
                calling: self.in_folder(id).any(App::is_calling),
            };
            self.list[index].unread = self.in_folder(id).map(|a| a.unread).sum();
            self.list[index].inside = Some(inside);
        }
    }

    pub fn get(&self, id: u64) -> Option<&App> {
        self.list.iter().find(|a| a.id == id)
    }

    /// The pins stay in front, so an app can only go where others of its kind are.
    pub fn neighbors(&self, id: u64) -> Option<(usize, std::ops::Range<usize>)> {
        let shown = self.on_bar();
        let here = shown.iter().position(|a| a.id == id)?;
        let pins = shown.iter().take_while(|a| a.pin.is_some()).count();
        Some((here, if here < pins { 0..pins } else { pins..shown.len() }))
    }
}

/// Until a better name is known: the program's file name, and for apps that all
/// run in the same system program the window's title.
fn name_of(window: &WindowInfo) -> String {
    if let Some(own) = &window.relaunch {
        return own.name.clone();
    }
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
    Start(Launch),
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
            relaunch: None,
            exe: exe.into(),
            minimized: false,
            full: None,
            calling: false,
        }
    }

    fn pin(name: &str, app_id: Option<&str>, exe: Option<&str>) -> Pin {
        Pin {
            args: String::new(),
            icon: None,
            name: name.into(),
            open: format!("{name}.lnk"),
            app_id: app_id.map(String::from),
            exe: exe.map(String::from),
            inside: vec![],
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

    fn profile(handle: isize, directory: &str, id: &str) -> WindowInfo {
        let relaunch = Relaunch {
            command: format!(r#""C:\Browser\b.exe" --profile-directory="{directory}""#),
            name: format!("{directory} - Browser"),
            icon: Some(format!(r"C:\Data\{directory}\Profile.ico,0")),
        };
        WindowInfo { relaunch: Some(relaunch), ..window(handle, Some(id), r"C:\Browser\b.exe") }
    }

    #[test]
    fn each_profile_of_a_browser_can_be_a_pin() {
        let mut apps = Apps::default();
        let any = pin("Browser", Some("Browser"), Some(r"c:\browser\b.exe"));
        let work = profile(1, "Profile 1", "Browser.UserData.Profile1");
        apps.update(std::slice::from_ref(&any), vec![work.clone()]);
        assert_eq!(apps.list.len(), 2);
        assert_eq!(apps.list[1].name, "Profile 1 - Browser");
        let own = apps.list[1].to_pin().unwrap();
        assert_eq!(
            (own.open.as_str(), own.args.as_str()),
            (r"C:\Browser\b.exe", r#"--profile-directory="Profile 1""#)
        );
        assert_eq!(own.icon.as_deref(), Some(r"C:\Data\Profile 1\Profile.ico,0"));
        // Written down and read again, both are there, and the window finds its own.
        let pins = pins_from_text(&pins_to_text(&[any, own.clone()])).unwrap();
        apps.update(&pins, vec![work]);
        assert_eq!(apps.list.iter().map(|a| a.windows.len()).collect::<Vec<_>>(), [0, 1]);
        apps.update(&pins, vec![]);
        assert_eq!(apps.list[1].target().unwrap(), Launch { open: own.open, args: own.args });
    }

    #[test]
    fn a_pin_for_any_profile_can_keep_to_one() {
        // The first profile has the id of the browser itself.
        let mut apps = Apps::default();
        let any = pin("Browser", Some("Browser"), Some(r"c:\browser\b.exe"));
        apps.update(std::slice::from_ref(&any), vec![]);
        assert_eq!(apps.list[0].pin_with_profile(), None);
        apps.update(&[any], vec![profile(1, "Default", "Browser")]);
        let kept = apps.list[0].pin_with_profile().unwrap();
        assert_eq!(
            (kept.name.as_str(), kept.app_id.as_deref()),
            ("Default - Browser", Some("Browser"))
        );
        assert_eq!(kept.args, r#"--profile-directory="Default""#);
        apps.update(&[kept], vec![profile(1, "Default", "Browser")]);
        assert_eq!(apps.list.len(), 1);
        assert_eq!(apps.list[0].pin_with_profile(), None);
        // A web app is started with a profile too, but there is nothing to choose.
        assert!(!names_a_profile("--profile-directory=Default --app-id=abc"));
    }

    #[test]
    fn apps_in_a_folder_are_behind_its_icon() {
        let own = |n: u32| pin(&format!("App {n}"), None, Some(&format!(r"c:\{n}.exe")));
        let window = |n: isize| window(n, None, &format!(r"c:\{n}.exe"));
        let folder = Pin::folder("Games", vec![own(1), own(2)]);
        let pins = pins_from_text(&pins_to_text(&[folder, own(3)])).unwrap();
        assert_eq!(pins[0].inside, [own(1), own(2)]);
        assert_eq!(pinned_apps(&pins).count(), 3);
        let mut apps = Apps::default();
        apps.update(&pins, vec![window(2), window(9)]);
        let names = |list: &[App]| list.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(apps.on_bar()), ["Games", "App 3", "9"]);
        assert_eq!(names(&apps.list[3..]), ["App 1", "App 2"]);
        let (games, second) = (apps.list[0].id, apps.list[4].id);
        assert!(apps.list[0].is_open() && !apps.list[0].is_active(2));
        apps.look_into_folders(2);
        assert!(apps.list[0].is_active(2));
        apps.look_into_folders(9);
        assert!(!apps.list[0].is_active(9));
        assert_eq!((apps.place_of(second), apps.place_of(games)), (games, games));
        assert_eq!((apps.list[0].target(), apps.list[0].to_pin()), (None, None));
        assert_eq!(apps.neighbors(games), Some((0, 0..2)));
        assert_eq!(apps.neighbors(second), None);
        // The numbers stay after a new name, and when an app leaves the folder.
        let renamed = [Pin::folder("Play", vec![own(2)]), own(1), own(3)];
        apps.update(&renamed, vec![window(2)]);
        assert_eq!(names(&apps.list), ["Play", "App 1", "App 3", "App 2"]);
        assert_eq!((apps.list[0].id, apps.list[3].id), (games, second));
        // The last app takes the folder with it.
        let mut left = renamed.to_vec();
        unpin(&mut left, |pin| *pin == own(2));
        assert_eq!(left, [own(1), own(3)]);
        apps.update(&left, vec![]);
        assert_eq!(names(&apps.list), ["App 1", "App 3"]);
    }

    #[test]
    fn pins_move_in_and_out_of_folders() {
        let own = |n: u32| pin(&format!("App {n}"), None, Some(&format!(r"c:\{n}.exe")));
        let mut pins = vec![own(1), own(2), own(3)];
        wrap_pin(&mut pins, &own(2));
        assert_eq!(pins, [own(1), Pin::folder("Folder", vec![own(2)]), own(3)]);
        let folder = pins[1].clone();
        move_pin(&mut pins, &own(3), Some(&folder));
        assert_eq!(pins, [own(1), Pin::folder("Folder", vec![own(2), own(3)])]);
        // Already there, and a folder that is gone.
        let before = pins.clone();
        let now = pins[1].clone();
        move_pin(&mut pins, &own(3), Some(&now));
        move_pin(&mut pins, &own(1), Some(&folder));
        assert_eq!(pins, before);
        wrap_pin(&mut pins, &own(1));
        assert_eq!(pins[0].name, "Folder 2");
        move_pin(&mut pins, &own(1), None);
        assert_eq!(pins, before);
        move_pin(&mut pins, &own(2), None);
        assert_eq!(pins, [own(1), Pin::folder("Folder", vec![own(3)]), own(2)]);
        let other = Pin { args: "--new".into(), ..own(3) };
        replace_pin(&mut pins, &own(3), &other);
        assert_eq!(pins[1].inside, std::slice::from_ref(&other));
        let folder = pins[1].clone();
        unwrap_pin(&mut pins, &folder);
        assert_eq!(pins, [own(1), other, own(2)]);
    }

    #[test]
    fn unread_messages_are_in_some_titles() {
        for (title, app, count) in [
            ("(3) Discord | #general", "Discord", 3),
            ("(12) WhatsApp", "WhatsApp", 12),
            ("(99+) Chat", "Chat", 99),
            ("Telegram (7)", "Telegram", 7),
            ("Photos (2)", "File Explorer", 0),
            ("(draft) letter", "Writer", 0),
            ("() x", "x", 0),
            ("(20261) x", "x", 0),
            ("(+5) x", "x", 0),
            ("Discord", "Discord", 0),
        ] {
            assert_eq!(unread_in(title, app), count, "{title}");
        }
        // A video in a browser can be called anything, but a web app counts.
        let mut apps = Apps::default();
        let mut page = window(1, None, r"C:\b\chrome.exe");
        page.title = "(4) Videos".into();
        apps.update(&[], vec![page.clone()]);
        assert_eq!(apps.list[0].unread_in_titles(), 0);
        let command = r#""C:\b\chrome.exe" --app-id=abc"#.into();
        page.relaunch = Some(Relaunch { command, name: "Chat".into(), icon: None });
        apps.update(&[], vec![page]);
        assert_eq!(apps.list[0].unread_in_titles(), 4);
        assert_eq!(apps.list[0].private_window(), None);
    }

    #[test]
    fn a_browser_has_private_windows_in_the_same_profile() {
        let chrome = r"C:\b\chrome.exe";
        let mut pin = pin("Web", Some("Chrome"), Some(chrome));
        let mut apps = Apps::default();
        apps.update(std::slice::from_ref(&pin), vec![]);
        let launch = |args: &str| Some(Launch { open: chrome.into(), args: args.into() });
        assert_eq!(apps.list[0].private_window(), launch("--incognito"));
        pin.args = r#"--profile-directory="Profile 1""#.into();
        apps.update(&[pin], vec![]);
        let args = r#"--profile-directory="Profile 1" --incognito"#;
        assert_eq!(apps.list[0].private_window(), launch(args));
        apps.update(&[], vec![window(1, None, r"C:\notes.exe")]);
        assert_eq!(apps.list[0].private_window(), None);
    }

    #[test]
    fn files_are_opened_with_the_program_itself() {
        let mut apps = Apps::default();
        let chat = pin("Chat", Some("chat"), Some(r"c:\chat\Update.exe"));
        apps.update(&[chat], vec![window(1, Some("chat"), r"c:\chat\app-1\Chat.exe")]);
        let files = [r"C:\my pictures\a.png".to_string(), r"D:\".into()];
        let found = apps.list[0].open_with(&files).unwrap();
        assert_eq!(found.open, r"c:\chat\app-1\Chat.exe");
        assert_eq!(found.args, r#""C:\my pictures\a.png" "D:\\""#);
        assert_eq!(apps.list[0].open_with(&[]), None);
        apps.update(&[], vec![window(1, Some("Mail!App"), r"C:\mail.exe")]);
        assert_eq!(apps.list[0].open_with(&files), None);
    }

    #[test]
    fn a_command_is_a_program_and_the_rest() {
        let split = |command: &str| {
            let relaunch = Relaunch { command: command.into(), name: String::new(), icon: None };
            relaunch.launch().map(|l| (l.open, l.args))
        };
        let is = |open: &str, args: &str| Some((open.to_string(), args.to_string()));
        assert_eq!(split(r#""C:\a b\c.exe" --x="y z""#), is(r"C:\a b\c.exe", r#"--x="y z""#));
        assert_eq!(split(r"C:\a b\c.EXE /n"), is(r"C:\a b\c.EXE", "/n"));
        assert_eq!(split(r"C:\my.exercise\run it"), is(r"C:\my.exercise\run", "it"));
        assert_eq!(split("shell:::{ED228FDF}"), is("shell:::{ED228FDF}", ""));
        assert_eq!(split("é.exe /ü"), is("é.exe", "/ü"));
        assert_eq!(split(r#""broken"#), None);
        assert_eq!(split("  "), None);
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
        assert_eq!(apps.list[0].target().unwrap(), r"shell:AppsFolder\Mail_8wek!App".into());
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
