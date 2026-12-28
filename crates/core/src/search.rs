//! What Start can open, and which entries fit what was typed.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::apps::Pin;
use crate::style::{Style, StyleName};
use crate::theme::Theme;
use crate::web::Engine;
use crate::{countdown, math, units};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The result of a calculation or a conversion.
    Answer,
    /// A timer in the pill, in seconds.
    Timer(u32),
    /// Another look for the bar.
    Theme(Theme),
    /// Another shape.
    Style(StyleName),
    /// Opens the browser.
    Web,
    App,
    Setting,
    Session(Session),
    Folder,
    File,
}

/// What the power button offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

impl Session {
    pub const ALL: [Self; 5] =
        [Self::Lock, Self::Sleep, Self::SignOut, Self::Restart, Self::ShutDown];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Sleep => "Sleep",
            Self::SignOut => "Sign out",
            Self::Restart => "Restart",
            Self::ShutDown => "Shut down",
        }
    }

    /// Closes the user's programs, so Start asks first.
    pub const fn closes_everything(self) -> bool {
        matches!(self, Self::SignOut | Self::Restart | Self::ShutDown)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    pub name: String,
    /// What Explorer opens, or the text of an answer. Different for all entries.
    pub open: String,
    /// The folder of a file, or more words that find a settings page.
    pub note: String,
    /// The program, if this is an app with one.
    pub exe: Option<String>,
    /// Windows can run it as administrator.
    pub admin: bool,
}

/// Where Windows keeps an entry for each app.
pub const APPS: &str = r"shell:AppsFolder\";

impl Entry {
    pub fn app(name: String, id: &str, exe: Option<String>) -> Self {
        let admin = exe.is_some();
        Self { kind: Kind::App, name, open: format!("{APPS}{id}"), note: String::new(), exe, admin }
    }

    pub fn file(name: String, path: String, folder: bool) -> Self {
        let kind = if folder { Kind::Folder } else { Kind::File };
        let note = path.rsplit_once('\\').map_or("", |(folder, _)| folder).to_string();
        let ending = path.rsplit_once('.').map_or("", |(_, ending)| ending).to_lowercase();
        // Only for these, Windows has the word in its own menu.
        let admin = !folder && matches!(ending.as_str(), "exe" | "bat" | "cmd");
        Self { kind, name, open: path, note, exe: None, admin }
    }

    /// For everything that isn't a program or a file.
    fn made(kind: Kind, name: String, open: String, note: &str) -> Self {
        Self { kind, name, open, note: note.into(), exe: None, admin: false }
    }

    pub fn is_same_as(&self, pin: &Pin) -> bool {
        let exe = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
        self.open == pin.open
            || self.app_id().is_some_and(|id| pin.app_id.as_deref() == Some(id))
            || pin.app_id.is_none() && exe(&self.exe, &pin.exe)
    }

    fn app_id(&self) -> Option<&str> {
        self.open.strip_prefix(APPS)
    }

    /// The file behind it, for its folder and its properties.
    pub fn file_path(&self) -> Option<&str> {
        match self.kind {
            Kind::App => self.exe.as_deref(),
            Kind::File | Kind::Folder => Some(&self.open),
            _ => None,
        }
    }

    pub fn to_pin(&self) -> Pin {
        // An id with a path or a `{…}` in it was made up by Windows. The app's
        // windows don't carry it, so they are found by their program.
        let own = |id: &&str| !id.contains(['\\', '{']);
        Pin {
            name: self.name.clone(),
            open: self.open.clone(),
            app_id: self.app_id().filter(own).map(String::from),
            exe: self.exe.clone(),
            ..Pin::default()
        }
    }

    /// The browser itself, for a pin with one of its profiles. The profile is
    /// behind the browser's id then, with a dot in between.
    pub fn is_browser_of(&self, pin: &Pin) -> bool {
        let same_exe =
            matches!((&self.exe, &pin.exe), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
        let id = pin.app_id.as_deref().zip(self.app_id());
        same_exe
            && id.is_some_and(|(id, own)| id.strip_prefix(own).is_some_and(|r| r.starts_with('.')))
    }
}

/// How often each entry was opened. It stays on this PC.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    opened: HashMap<String, u32>,
}

impl Usage {
    const MOST: usize = 300;

    pub fn from_text(text: &str) -> Self {
        toml::from_str(text).unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        toml::to_string(self).expect("usage is plain text")
    }

    pub fn count(&self, open: &str) -> u32 {
        self.opened.get(open).copied().unwrap_or(0)
    }

    pub fn add(&mut self, open: &str) {
        *self.opened.entry(open.into()).or_default() += 1;
        if self.opened.len() > Self::MOST || self.count(open) > 1000 {
            // Old habits fade, and entries that were used once disappear.
            self.opened.values_mut().for_each(|n| *n /= 2);
            self.opened.retain(|_, n| *n > 0);
        }
    }
}

/// How well a name fits. Both must be in lower case. More is better.
pub fn score(query: &str, name: &str) -> Option<u32> {
    if query.is_empty() {
        return None;
    }
    if name == query {
        return Some(1000);
    }
    if name.starts_with(query) {
        return Some(900);
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    if let Some(place) = words.iter().position(|w| w.starts_with(query)) {
        return Some(800 - 10 * (place as u32).min(5));
    }
    if query.contains(' ') {
        // Every word has to be there, in any order.
        let scores: Option<Vec<u32>> =
            query.split_whitespace().map(|word| score(word, name)).collect();
        let scores = scores.filter(|s| !s.is_empty())?;
        return Some(scores.iter().sum::<u32>() / scores.len() as u32 - 50);
    }
    let long = query.chars().count();
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if long >= 2 && initials.starts_with(query) {
        return Some(700);
    }
    if long >= 2 && name.contains(query) {
        return Some(600);
    }
    if long >= 4 && words.iter().any(|w| almost_starts_with(w, query)) {
        return Some(400);
    }
    (long >= 3 && has_in_order(name, query)).then_some(200)
}

/// One letter is wrong, missing, too much, or two are swapped.
fn almost_starts_with(word: &str, query: &str) -> bool {
    let (word, query): (Vec<char>, Vec<char>) = (word.chars().collect(), query.chars().collect());
    let same = word.iter().zip(&query).take_while(|(a, b)| a == b).count();
    if same == 0 {
        return false; // The first letter is almost always right.
    }
    let (w, q) = (&word[same..], &query[same..]);
    let rest = |w: &[char], q: &[char]| w.starts_with(q);
    match (w, q) {
        (_, []) => true,
        ([], q) => q.len() == 1,
        (w, q) => {
            rest(&w[1..], &q[1..])
                || rest(w, &q[1..])
                || rest(&w[1..], q)
                || w.len() > 1
                    && q.len() > 1
                    && w[0] == q[1]
                    && w[1] == q[0]
                    && rest(&w[2..], &q[2..])
        }
    }
}

fn has_in_order(name: &str, query: &str) -> bool {
    let mut letters = name.chars();
    query.chars().next() == name.chars().next() && query.chars().all(|q| letters.any(|n| n == q))
}

/// The entries that fit best, and the answer first if the text is math.
pub fn find(
    text: &str,
    apps: &[Entry],
    files: &[Entry],
    usage: &Usage,
    engine: Engine,
) -> Vec<Entry> {
    const MOST: usize = 24;
    /// Low enough to stay out of the way, high enough to be seen without scrolling.
    const WEB: usize = 7;
    let web = |words: &str| {
        engine.address(words).map(|address| {
            let name = format!("Search for {}", words.trim());
            Entry::made(Kind::Web, name, address, engine.name())
        })
    };
    if let Some(words) = text.trim_start().strip_prefix('?').filter(|_| engine != Engine::Off) {
        return web(words).into_iter().collect();
    }
    let query = text.trim().to_lowercase();
    let mut found: Vec<(u32, Entry)> = Vec::new();
    let mut offer = |entry: Entry, extra: u32| {
        let by_name = score(&query, &entry.name.to_lowercase());
        // Other words for a settings page are worth a bit less than its name.
        let words = !matches!(entry.kind, Kind::App | Kind::File | Kind::Folder);
        let by_note = words.then(|| score(&query, &entry.note)).flatten();
        let best = by_name.max(by_note.map(|n| n.saturating_sub(150)));
        if let Some(best) = best {
            let habit = (usage.count(&entry.open) * 20).min(160);
            // A shorter name fits the same letters better.
            let length = (entry.name.chars().count() as u32).min(40);
            found.push((best + habit + extra - length, entry));
        }
    };
    apps.iter().for_each(|a| offer(a.clone(), 220));
    SETTINGS.iter().for_each(|s| offer(setting(s), 100));
    for session in Session::ALL {
        let (name, open) = (session.name(), format!("session:{}", session.name()));
        let note = match session {
            Session::Lock => "lock screen",
            Session::Sleep => "standby suspend",
            Session::SignOut => "log out logout log off",
            Session::Restart => "reboot",
            Session::ShutDown => "shutdown power off turn off",
        };
        offer(Entry::made(Kind::Session(session), name.into(), open, note), 100);
    }
    for theme in Theme::ALL {
        let (name, open) = (format!("{} theme", theme.name()), format!("theme:{}", theme.key()));
        offer(Entry::made(Kind::Theme(theme), name, open, "theme look colors cuttlebar"), 60);
    }
    for style in Style::ALL {
        let (name, open) = (format!("{} style", style.name()), format!("style:{}", style.key()));
        offer(Entry::made(Kind::Style(style), name, open, "style shape bar cuttlebar"), 60);
    }
    files.iter().for_each(|f| offer(f.clone(), 0));
    // The names of equal entries decide, so the order never jumps by itself.
    found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.name.cmp(&y.name)));
    let mut list: Vec<Entry> = answer(text).into_iter().collect();
    // The index can list a file twice, and once is enough.
    let mut seen = HashSet::new();
    let once = found.into_iter().map(|(_, e)| e).filter(|e| seen.insert(e.open.clone()));
    list.extend(once.take(MOST));
    if let Some(page) = web(text) {
        list.insert(list.len().min(WEB), page);
    }
    list
}

/// For text that is a question by itself, and not the name of something.
fn answer(text: &str) -> Option<Entry> {
    if let Some(seconds) = countdown::read(text) {
        let name = format!("Timer for {}", countdown::spoken(seconds));
        return Some(Entry::made(Kind::Timer(seconds), name, format!("timer:{seconds}"), ""));
    }
    if let Some(answer) = math::solve(text) {
        return Some(Entry::made(Kind::Answer, answer.clone(), answer, text.trim()));
    }
    let answer = units::convert(text)?;
    Some(Entry::made(Kind::Answer, answer.text, answer.number, text.trim()))
}

fn setting((page, name, words): &(&str, &str, &str)) -> Entry {
    Entry {
        kind: Kind::Setting,
        name: (*name).into(),
        open: format!("ms-settings:{page}"),
        note: (*words).into(),
        exe: None,
        admin: false,
    }
}

/// Pages of the Windows settings: address, name, other words for it. The
/// addresses are from "Launch the Windows Settings app" on Microsoft Learn.
#[rustfmt::skip]
const SETTINGS: &[(&str, &str, &str)] = &[
    ("", "Settings", "windows settings control panel preferences options"),
    ("bluetooth", "Bluetooth", "devices headphones pair wireless"),
    ("connecteddevices", "Connected devices", "usb devices"),
    ("printers", "Printers and scanners", "print"),
    ("mousetouchpad", "Mouse", "pointer speed scroll"),
    ("devices-touchpad", "Touchpad", "gestures scroll tap"),
    ("camera", "Camera", "webcam"),
    ("typing", "Typing", "keyboard autocorrect"),
    ("pen", "Pen and Windows Ink", "stylus"),
    ("autoplay", "AutoPlay", "usb drive"),
    ("usb", "USB", "charging"),
    ("network-status", "Network and internet", "connection ip"),
    ("network-wifi", "Wi-Fi", "wifi wlan wireless internet"),
    ("network-wifisettings", "Known Wi-Fi networks", "wifi password saved forget"),
    ("network-ethernet", "Ethernet", "lan cable ip"),
    ("network-vpn", "VPN", "tunnel"),
    ("network-mobilehotspot", "Mobile hotspot", "share internet tethering"),
    ("network-airplanemode", "Airplane mode", "flight radio"),
    ("network-proxy", "Proxy", "server"),
    ("network-advancedsettings", "Advanced network settings", "adapter reset dns"),
    ("personalization", "Personalization", "look theme customize"),
    ("personalization-background", "Background", "wallpaper desktop picture"),
    ("personalization-colors", "Colors", "dark mode light mode accent transparency"),
    ("themes", "Themes", "look icons cursor"),
    ("lockscreen", "Lock screen", "picture login"),
    ("personalization-lighting", "Dynamic lighting", "rgb keyboard"),
    ("fonts", "Fonts", "font install"),
    ("taskbar", "Taskbar", "windows taskbar"),
    ("appsfeatures", "Installed apps", "uninstall remove program apps"),
    ("defaultapps", "Default apps", "browser open with"),
    ("startupapps", "Startup apps", "autostart boot login"),
    ("optionalfeatures", "Optional features", "add feature"),
    ("yourinfo", "Your info", "account picture profile"),
    ("emailandaccounts", "Email and accounts", "mail"),
    ("signinoptions", "Sign-in options", "password pin fingerprint face hello"),
    ("otherusers", "Other users", "family add account"),
    ("backup", "Windows backup", "sync onedrive"),
    ("dateandtime", "Date and time", "clock timezone time zone"),
    ("regionlanguage", "Language and region", "keyboard layout format"),
    ("speech", "Speech", "voice"),
    ("gaming-gamebar", "Game Bar", "xbox overlay"),
    ("gaming-gamemode", "Game Mode", "games performance"),
    ("gaming-gamedvr", "Captures", "record screen clip game"),
    ("easeofaccess-display", "Text size", "accessibility bigger font"),
    ("easeofaccess-visualeffects", "Visual effects", "accessibility animation transparency"),
    ("easeofaccess-mousepointer", "Mouse pointer", "accessibility cursor size color"),
    ("easeofaccess-magnifier", "Magnifier", "accessibility zoom"),
    ("easeofaccess-colorfilter", "Color filters", "accessibility color blind"),
    ("easeofaccess-highcontrast", "Contrast themes", "accessibility high contrast"),
    ("easeofaccess-narrator", "Narrator", "accessibility screen reader"),
    ("easeofaccess-closedcaptioning", "Captions", "accessibility subtitles live"),
    ("easeofaccess-keyboard", "Keyboard", "accessibility sticky keys"),
    ("privacy-general", "Privacy", "advertising"),
    ("privacy-location", "Location", "privacy gps"),
    ("privacy-webcam", "Camera access", "privacy webcam permission"),
    ("privacy-microphone", "Microphone access", "privacy permission"),
    ("privacy-notifications", "Notification access", "privacy permission"),
    ("windowsdefender", "Windows Security", "defender antivirus virus firewall"),
    ("search-permissions", "Search permissions", "history cloud"),
    ("search", "Searching Windows", "index files"),
    ("windowsupdate", "Windows Update", "check for updates"),
    ("windowsupdate-history", "Update history", "installed updates"),
    ("windowsupdate-optionalupdates", "Optional updates", "drivers"),
    ("delivery-optimization", "Delivery optimization", "update download"),
    ("recovery", "Recovery", "reset pc advanced startup"),
    ("troubleshoot", "Troubleshoot", "problem fix"),
    ("activation", "Activation", "product key licence"),
    ("findmydevice", "Find my device", "lost"),
    ("developers", "For developers", "developer mode"),
    ("display", "Display", "screen resolution brightness scale monitor refresh"),
    ("display-advanced", "Advanced display", "refresh rate hz"),
    ("display-advancedgraphics", "Graphics", "gpu hdr"),
    ("nightlight", "Night light", "blue light warm"),
    ("sound", "Sound", "audio speaker volume microphone"),
    ("apps-volume", "Volume mixer", "audio app volume"),
    ("sound-devices", "Sound devices", "audio output input"),
    ("notifications", "Notifications", "do not disturb banner"),
    ("quiethours", "Focus", "do not disturb assist"),
    ("powersleep", "Power and battery", "sleep energy screen off"),
    ("storagesense", "Storage", "disk space drive clean"),
    ("disksandvolumes", "Disks and volumes", "partition drive"),
    ("multitasking", "Multitasking", "snap windows desktops"),
    ("clipboard", "Clipboard", "copy paste history"),
    ("remotedesktop", "Remote Desktop", "rdp"),
    ("project", "Projecting to this PC", "cast"),
    ("about", "About this PC", "system info specs name version"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Entry {
        Entry::app(name.into(), &name.replace(' ', "."), None)
    }

    fn apps() -> Vec<Entry> {
        ["Google Chrome", "Visual Studio Code", "Spotify", "Paint", "Calculator", "Character Map"]
            .map(app)
            .into()
    }

    fn first(text: &str) -> String {
        let found = find(text, &apps(), &[], &Usage::default(), Engine::Off);
        found.first().map(|e| e.name.clone()).unwrap_or_default()
    }

    #[test]
    fn the_right_entry_comes_first() {
        for (text, name) in [
            ("chr", "Google Chrome"),
            ("goo", "Google Chrome"),
            ("vsc", "Visual Studio Code"),
            ("code", "Visual Studio Code"),
            ("studio visual", "Visual Studio Code"),
            ("chorme", "Google Chrome"),
            ("sptify", "Spotify"),
            ("CALC", "Calculator"),
            ("wifi", "Wi-Fi"),
            ("bluet", "Bluetooth"),
            ("wallpaper", "Background"),
            ("uninstall", "Installed apps"),
            ("reboot", "Restart"),
            ("shutdown", "Shut down"),
            ("12*12", "144"),
            ("10 km in miles", "6.21371 mi"),
            ("timer 10", "Timer for 10 minutes"),
            ("aurora", "Aurora theme"),
            ("dark", "Dark theme"),
        ] {
            assert_eq!(first(text), name, "{text}");
        }
        assert_eq!(first("zzzz"), "");
        assert_eq!(first(" "), "");
    }

    #[test]
    fn the_web_comes_last_and_only_when_it_is_on() {
        let found = |text: &str, engine| find(text, &apps(), &[], &Usage::default(), engine);
        assert!(found("c", Engine::Off).iter().all(|e| e.kind != Kind::Web));
        assert_eq!(found("zzzz", Engine::Off), []);
        let many = found("c", Engine::Bing);
        assert_eq!(many.iter().position(|e| e.kind == Kind::Web), Some(7));
        let only = found("low tide today", Engine::DuckDuckGo);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].open, "https://duckduckgo.com/?q=low%20tide%20today");
        // A question mark skips the apps.
        let asked = found("? chrome", Engine::Google);
        assert_eq!((asked.len(), asked[0].name.as_str()), (1, "Search for chrome"));
        assert_eq!(found("?", Engine::Google), []);
    }

    #[test]
    fn what_is_used_often_moves_up() {
        let mut usage = Usage::default();
        let found = |usage: &Usage| find("c", &apps(), &[], usage, Engine::Off)[0].name.clone();
        assert_eq!(found(&usage), "Calculator");
        for _ in 0..3 {
            usage.add(&app("Character Map").open);
        }
        assert_eq!(found(&usage), "Character Map");
        assert_eq!(Usage::from_text(&usage.to_text()), usage);
        assert_eq!(Usage::from_text("nonsense ["), Usage::default());
    }

    #[test]
    fn usage_does_not_grow_forever() {
        let mut usage = Usage::default();
        for n in 0..1000 {
            usage.add(&format!("file {n}"));
            usage.add("often");
        }
        assert!(usage.opened.len() <= Usage::MOST && usage.count("often") > 10);
    }

    #[test]
    fn files_know_their_folder_and_apps_beat_them() {
        let file =
            Entry::file("chrome notes.txt".into(), r"C:\docs\chrome notes.txt".into(), false);
        assert_eq!((file.note.as_str(), file.kind), (r"C:\docs", Kind::File));
        let found = find("chrome", &apps(), &[file], &Usage::default(), Engine::Off);
        assert_eq!(found[0].name, "Google Chrome");
        assert_eq!(found[1].name, "chrome notes.txt");
    }

    #[test]
    fn a_pin_from_start_finds_the_windows() {
        let exe = Some(r"C:\Git\git-bash.exe".to_string());
        let made_up = Entry::app("Git Bash".into(), r"{6D8}\Git\git-bash.exe", exe.clone());
        let pin = made_up.to_pin();
        assert_eq!((pin.app_id.as_ref(), &pin.exe), (None, &exe));
        assert!(made_up.is_same_as(&pin));
        let own = Entry::app("Spotify".into(), "Spotify.AB!Spotify", None).to_pin();
        assert_eq!(own.app_id.as_deref(), Some("Spotify.AB!Spotify"));
        assert_eq!(own.open, r"shell:AppsFolder\Spotify.AB!Spotify");
    }

    #[test]
    fn settings_pages_are_listed_once() {
        for (index, (page, name, words)) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[index + 1..].iter().all(|s| s.0 != *page && s.1 != *name), "{name}");
            assert_eq!(*words, words.to_lowercase());
        }
    }
}
