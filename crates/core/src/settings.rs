//! The settings. Each one is a single entry in the list below. The file, the
//! settings window and the defaults are all made from that list.
//!
//! People edit the file by hand, so it explains itself, and a mistake in it
//! never costs more than one value.

use serde::{Deserialize, Serialize};

use crate::app::APP_NAME;
use crate::color::Color;
use crate::keyboard::Taken;
use crate::style::{Corners, Haze, Marks, Place, Sign, Style, StyleName};
use crate::theme::Theme;
use crate::weather::WeatherWish;
use crate::web::Engine;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartPlace {
    #[default]
    Bar,
    Top,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Degrees {
    #[default]
    Celsius,
    Fahrenheit,
}

/// When the bar goes below the edge of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hiding {
    #[default]
    Never,
    /// While a window on its monitor is maximized.
    Full,
    Always,
}

/// Where the widgets are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeskSide {
    Left,
    /// Icons usually begin on the left.
    #[default]
    Right,
}

/// `None` takes the color from the wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Accent(pub Option<u32>);

impl TryFrom<String> for Accent {
    type Error = String;
    fn try_from(name: String) -> Result<Self, String> {
        if name == "wallpaper" {
            return Ok(Self(None));
        }
        let hex = name.strip_prefix('#').filter(|h| h.len() == 6);
        let color = hex.and_then(|h| u32::from_str_radix(h, 16).ok());
        color.map(|c| Self(Some(c))).ok_or_else(|| format!("{name} is not a color"))
    }
}

impl From<Accent> for String {
    fn from(accent: Accent) -> Self {
        accent.0.map_or(Self::from("wallpaper"), |a| format!("#{a:06X}"))
    }
}

impl Accent {
    pub fn color(self) -> Option<Color> {
        self.0.map(Color::rgb)
    }
}

/// Pages of the settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Look,
    Bar,
    Start,
    Keys,
    Desktop,
    Windows,
    Extras,
    Games,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::Look,
        Self::Bar,
        Self::Start,
        Self::Keys,
        Self::Desktop,
        Self::Windows,
        Self::Extras,
        Self::Games,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Look => "Look",
            Self::Bar => "Bar",
            Self::Start => "Start",
            Self::Keys => "Keys",
            Self::Desktop => "Desktop",
            Self::Windows => "Windows",
            Self::Extras => "Extras",
            Self::Games => "Games",
        }
    }
}

/// How a setting can be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Switch,
    /// The value in the file and the word in the window.
    Choice(&'static [(&'static str, &'static str)]),
    Number {
        least: u32,
        most: u32,
        step: u32,
        unit: &'static str,
    },
    Accent,
    /// One round sample for each theme.
    Theme,
    /// A small drawing of each style.
    Style,
    Text {
        hint: &'static str,
    },
    /// Names, with commas between them.
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub key: &'static str,
    pub group: Group,
    pub title: &'static str,
    pub help: &'static str,
    pub kind: Kind,
}

macro_rules! settings {
    ($($key:ident: $type:ty = $default:expr, $group:ident, $kind:expr, $title:literal, $help:literal;)*) => {
        #[derive(Debug, Clone, PartialEq)]
        pub struct Settings {
            $(#[doc = $help] pub $key: $type,)*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($key: $default,)* }
            }
        }

        pub const ITEMS: &[Item] = &[$(Item {
            key: stringify!($key),
            group: Group::$group,
            title: $title,
            help: $help,
            kind: $kind,
        },)*];

        impl Settings {
            pub fn get(&self, key: &str) -> Option<toml::Value> {
                match key {
                    $(stringify!($key) => toml::Value::try_from(&self.$key).ok(),)*
                    _ => None,
                }
            }

            fn put(&mut self, key: &str, value: toml::Value) -> bool {
                match key {
                    $(stringify!($key) => take(value, &mut self.$key),)*
                    _ => false,
                }
            }
        }
    };
}

const ENGINES: Kind =
    Kind::Choice(&[("off", "Off"), ("duckduckgo", "Duck"), ("google", "Google"), ("bing", "Bing")]);
const PLACES: Kind = Kind::Choice(&[("bar", "At the bar"), ("top", "At the top")]);
const HIDING: Kind =
    Kind::Choice(&[("never", "Never"), ("full", "Full windows"), ("always", "Always")]);
const SIDES: Kind = Kind::Choice(&[("left", "Left"), ("right", "Right")]);
const DEGREES: Kind = Kind::Choice(&[("celsius", "Celsius"), ("fahrenheit", "Fahrenheit")]);
const SIZE: Kind = Kind::Number { least: 60, most: 160, step: 5, unit: "%" };

settings! {
    style: StyleName = StyleName::default(), Look, Kind::Style,
        "Style", "The shape of the bar.";
    theme: Theme = Theme::Auto, Look, Kind::Theme,
        "Theme", "Auto follows Windows. The last five have colors of their own.";
    accent: Accent = Accent(None), Look, Kind::Accent,
        "Accent color", "The first one follows the theme or your wallpaper. The file also takes any other color, like #5BB8B0.";
    marks: Marks = Marks::Auto, Look, Kind::Choice(Marks::WORDS),
        "Open apps", "How they are marked. Auto leaves it to the style.";
    corners: Corners = Corners::Auto, Look, Kind::Choice(Corners::WORDS),
        "Corners", "Of the bar and of what is on it.";
    glass: Haze = Haze::Auto, Look, Kind::Choice(Haze::WORDS),
        "Glass", "How much shines through. Clear is as thin as the text allows.";
    size: u32 = 100, Look, SIZE,
        "Size", "Size of the bar.";
    grow_icons: bool = true, Look, Kind::Switch,
        "Icons grow", "Icons grow a little under the pointer.";
    day_night: bool = false, Look, Kind::Switch,
        "Light by day, dark by night", "Follows the sun with the theme Auto. The city for it is on the Desktop page.";
    saver: bool = true, Look, Kind::Switch,
        "Save energy", "While Windows saves energy, the glass is plain and nothing is animated.";
    bar_place: Place = Place::Center, Bar, Kind::Choice(Place::WORDS),
        "Place of the bar", "Where it is on the lower edge of the screen.";
    top_strip: bool = true, Bar, Kind::Switch,
        "Strip at the top", "The app in front with a menu for its window. The clock and the signs move up there.";
    auto_hide: Hiding = Hiding::Never, Bar, HIDING,
        "Hide the bar", "It comes back when the pointer touches the lower edge. Full windows means only while a window is maximized.";
    previews: bool = true, Bar, Kind::Switch,
        "Window previews", "Rest the pointer on an app to see its windows live.";
    badges: bool = true, Bar, Kind::Switch,
        "Unread messages", "A number on the icon, from the titles of the app's windows and from its new notifications.";
    app_volume: bool = true, Bar, Kind::Switch,
        "Volume of one app", "Turn the wheel over an icon to make only that app louder or quieter.";
    status: bool = true, Bar, Kind::Switch,
        "Network and battery", "Small signs next to the clock. A click on them opens the quick settings.";
    notifications: bool = true, Bar, Kind::Switch,
        "Notifications", "The panel above the clock lists the notifications of Windows. They stay on this PC.";
    background_apps: bool = true, Bar, Kind::Switch,
        "Apps in the background", "Quick settings show the programs that have put an icon next to the Windows clock.";
    load: bool = false, Bar, Kind::Switch,
        "Processor and memory", "The pill shows how busy the PC is while nothing plays. Its panel always does.";
    side_strip: bool = false, Bar, Kind::Switch,
        "Windows at the side", "Touch the left edge of the screen to see the windows you used last.";
    start_button: bool = true, Start, Kind::Switch,
        "Start button", "Shows the Start button on the bar.";
    start_sign: Sign = Sign::Moon, Start, Kind::Choice(Sign::WORDS),
        "Sign on the Start button", "The moon is Cuttlebar's own sign.";
    start_place: StartPlace = StartPlace::Bar, Start, PLACES,
        "Where Start opens", "Above the bar, or near the top of the screen.";
    most_used: bool = true, Start, Kind::Switch,
        "Most used apps", "Start shows the apps that you open most above all others. The count stays on this PC.";
    find_files: bool = true, Start, Kind::Switch,
        "Find files", "Start also looks for files, with the index that Windows keeps on this PC.";
    web: Engine = Engine::Off, Start, ENGINES,
        "Search the web", "Adds a line that opens your browser. Nothing is sent before you choose it.";
    win_key: bool = true, Keys, Kind::Switch,
        "Windows key opens Start", "Off gives the key back to Windows. Shortcuts like Win+E always stay with Windows.";
    alt_tab: bool = true, Keys, Kind::Switch,
        "Alt+Tab shows live windows", "Type while you hold Alt to filter. Off gives the key back to Windows.";
    win_tab: bool = true, Keys, Kind::Switch,
        "Win+Tab shows all windows", "Off gives the key back to Windows, which then shows its Task View.";
    number_keys: bool = true, Keys, Kind::Switch,
        "Win+1 to Win+0 open apps", "In the order of the bar, and with Shift a new window. Off gives the keys back to Windows.";
    clip_key: bool = true, Keys, Kind::Switch,
        "Win+V shows what you copied", "Only while the clipboard history is on. Off gives the key back to Windows.";
    undo_key: bool = true, Keys, Kind::Switch,
        "Ctrl+Alt+Shift+U goes back", "Brings the previous shell back, even when the bar is frozen. A change counts from the next start.";
    widgets: bool = true, Desktop, Kind::Switch,
        "Widgets on the desktop", "They lie behind all windows. Clicks go through them to the icons below.";
    widget_side: DeskSide = DeskSide::Right, Desktop, SIDES,
        "Side of the screen", "Where the widgets are.";
    widget_clock: bool = true, Desktop, Kind::Switch,
        "Large clock", "The time and the date.";
    widget_month: bool = true, Desktop, Kind::Switch,
        "Month", "A small calendar.";
    widget_world: bool = true, Desktop, Kind::Switch,
        "World clock", "The time in up to four cities.";
    cities: Vec<String> = ["London", "New York", "Dubai", "Tokyo"].map(Into::into).into(), Desktop, Kind::List,
        "Cities for the world clock", "Large cities, in English. Worked out on this PC.";
    widget_sun: bool = true, Desktop, Kind::Switch,
        "Sun", "When it rises and sets, and where it is now. Worked out on this PC.";
    sun_place: String = String::new(), Desktop, Kind::Text { hint: "From the time zone" },
        "City for the sun", "A large city near you. Empty takes one from your time zone.";
    widget_weather: bool = true, Desktop, Kind::Switch,
        "Weather", "Only while the weather is on, on the page with the extras.";
    quick_note: bool = true, Extras, Kind::Switch,
        "Quick note", "Click the lower right corner of the screen to write something down.";
    clipboard: bool = false, Extras, Kind::Switch,
        "Clipboard history", "Keeps the last 40 texts you copied, in memory only. Skips what password managers mark as private.";
    weather: bool = false, Extras, Kind::Switch,
        "Weather", "Shown above the calendar. Asks open-meteo.com every 30 minutes and sends only the place below.";
    weather_place: String = String::new(), Extras, Kind::Text { hint: "A town, then Enter" },
        "Place for the weather", "Cuttlebar never looks for your location by itself.";
    degrees: Degrees = Degrees::Celsius, Extras, DEGREES,
        "Degrees", "The unit of the weather.";
    updates: bool = true, Extras, Kind::Switch,
        "Look for updates", "Asks GitHub for a new version once a day and after a start. A notice with a button tells you about it.";
    title_buttons: bool = false, Windows, Kind::Switch,
        "Own window buttons", "Draws round buttons over the ones of the window in front. Nothing in the other program is changed.";
    title_skip: Vec<String> = Vec::new(), Windows, Kind::List,
        "Programs without them", "For programs where the buttons are somewhere else, like Name.exe.";
    to_icon: bool = true, Windows, Kind::Switch,
        "Minimize into the icon", "Windows plays its animation towards the icon on the bar.";
    games: Vec<String> = vec!["RobloxPlayerBeta.exe".into(), "GeometryDash.exe".into()], Games, Kind::List,
        "Games", "Programs that count as games. While one of them is full screen, the bar hides and takes no keys.";
}

impl Settings {
    /// False if the value doesn't fit. Then nothing changes.
    pub fn set(&mut self, key: &str, value: toml::Value) -> bool {
        let item = ITEMS.iter().find(|i| i.key == key);
        if let Some(Kind::Number { least, most, .. }) = item.map(|i| i.kind)
            && !value.as_integer().is_some_and(|n| (least.into()..=most.into()).contains(&n))
        {
            return false;
        }
        self.put(key, value)
    }

    /// Reads what it can. The second part lists the values that were ignored.
    pub fn from_text(text: &str) -> (Self, Vec<String>) {
        let table: toml::Table = match text.trim_start_matches('\u{FEFF}').parse() {
            Ok(table) => table,
            Err(e) => return (Self::default(), vec![format!("the file can't be read: {e}")]),
        };
        let mut settings = Self::default();
        let mut problems = Vec::new();
        for (key, value) in table {
            let shown = value.to_string();
            let value = renewed(&key, value);
            if !settings.set(&key, value) {
                problems.push(format!("ignored: {key} = {shown}"));
            }
        }
        (settings, problems)
    }

    pub fn to_text(&self) -> String {
        let mut text = format!(
            "# {APP_NAME} settings. Changes in the settings window apply at\n# once. After a change in this file, open the settings window or start the app again.\n"
        );
        for group in Group::ALL {
            text += &format!("\n# === {} ===\n", group.name());
            for item in ITEMS.iter().filter(|i| i.group == group) {
                let choices = match item.kind {
                    Kind::Switch => " true or false.".into(),
                    Kind::Choice(all) => {
                        let names: Vec<_> = all.iter().map(|(v, _)| format!("\"{v}\"")).collect();
                        format!(" One of {}.", names.join(", "))
                    }
                    Kind::Style => {
                        let names = Style::ALL.map(|s| format!("\"{}\"", s.key()));
                        format!(" One of {}.", names.join(", "))
                    }
                    Kind::Theme => {
                        let names = Theme::ALL.map(|t| format!("\"{}\"", t.key()));
                        format!(" One of {}.", names.join(", "))
                    }
                    Kind::Number { least, most, unit, .. } => {
                        format!(" From {least} to {most} {unit}.")
                    }
                    Kind::Accent | Kind::Text { .. } | Kind::List => String::new(),
                };
                let value = self.get(item.key).expect("every item has a value");
                text += &format!("\n# {}. {}{choices}\n", item.title, item.help);
                text += &format!("{} = {value}\n", item.key);
            }
        }
        text
    }

    /// `None` while nothing may be asked.
    pub fn weather_wish(&self) -> Option<WeatherWish> {
        let place = self.weather_place.trim();
        (self.weather && !place.is_empty()).then(|| WeatherWish {
            place: place.into(),
            fahrenheit: self.degrees == Degrees::Fahrenheit,
        })
    }

    /// `exe` is the full path of a program.
    pub fn is_game(&self, exe: &str) -> bool {
        let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
        self.games.iter().any(|g| g.eq_ignore_ascii_case(name))
    }

    pub fn taken_keys(&self) -> Taken {
        let clips = self.clipboard && self.clip_key;
        Taken {
            win: self.win_key,
            alt_tab: self.alt_tab,
            win_tab: self.win_tab,
            clips,
            numbers: self.number_keys,
        }
    }
}

/// A value from an older version, as it is written today.
fn renewed(key: &str, value: toml::Value) -> toml::Value {
    match (key, value.as_bool()) {
        // This was a switch up to 0.4.1.
        ("auto_hide", Some(on)) => if on { "always" } else { "never" }.into(),
        _ => value,
    }
}

fn take<'de, T: Deserialize<'de>>(value: toml::Value, into: &mut T) -> bool {
    match T::deserialize(value) {
        Ok(value) => {
            *into = value;
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_can_be_read() {
        let changed = Settings {
            style: StyleName::Deck,
            theme: Theme::Light,
            size: 125,
            grow_icons: false,
            accent: Accent(Some(0x00FF7F)),
            start_place: StartPlace::Top,
            undo_key: false,
            games: vec!["a \"quoted\" game.exe".into(), "b.exe".into()],
            ..Default::default()
        };
        for settings in [Settings::default(), changed] {
            assert_eq!(Settings::from_text(&settings.to_text()), (settings, vec![]));
        }
    }

    #[test]
    fn one_mistake_costs_one_value() {
        let text = "style = \"pebble\"\nsize = 900\ntheme = 7\nsice = 80\nundo_key = false";
        let (settings, problems) = Settings::from_text(text);
        assert_eq!((settings.style, settings.size), (StyleName::Pebble, 100));
        assert!(!settings.undo_key);
        assert_eq!(problems.len(), 3, "{problems:?}");
    }

    #[test]
    fn a_broken_file_gives_the_defaults() {
        let (settings, problems) = Settings::from_text("style = = 3");
        assert_eq!(settings, Settings::default());
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn a_switch_that_became_a_choice_keeps_its_meaning() {
        for (old, new) in [("true", Hiding::Always), ("false", Hiding::Never)] {
            let (settings, problems) = Settings::from_text(&format!("auto_hide = {old}"));
            assert_eq!((settings.auto_hide, problems), (new, vec![]));
        }
        assert_eq!(Settings::from_text("auto_hide = \"full\"").0.auto_hide, Hiding::Full);
        assert_eq!(Settings::from_text("auto_hide = 1").1.len(), 1);
    }

    #[test]
    fn games_are_found_by_file_name() {
        let settings = Settings { games: vec!["Game.exe".into()], ..Default::default() };
        assert!(settings.is_game(r"D:\Games\Thing\GAME.EXE"));
        assert!(!settings.is_game(r"D:\Games\Thing\notgame.exe"));
    }
}
