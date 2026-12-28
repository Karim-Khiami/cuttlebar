//! Quick settings: Wi-Fi, Bluetooth, brightness, the sound of each app, the
//! battery, and the programs that run in the background.

use std::collections::HashMap;

use crate::canvas::{Canvas, Hit};
use crate::color::Palette;
use crate::frame::{Align, Content, ImageId, Node, NodeId};
use crate::glyph::Glyph;
use crate::layout::DipRect;
use crate::pill::{Load, SoundRequest, Volume, speaker};
use crate::state::Command;
use crate::theme::Theme;
use crate::weather::{Weather, WeatherWish};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    /// Windows saves energy.
    pub saver: bool,
    pub minutes: Option<u32>,
}

/// How this PC reaches the internet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Connection {
    #[default]
    None,
    Wifi {
        name: String,
        /// From 0 to 4.
        bars: u8,
    },
    Cable,
}

/// `None` if the PC has no such radio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    /// Windows knows the password under this name.
    pub profile: Option<String>,
    pub bars: u8,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
}

/// The volume of one app.
#[derive(Debug, Clone, PartialEq)]
pub struct AppSound {
    /// The path of its program. Empty for the sounds of Windows itself.
    pub exe: String,
    pub name: String,
    pub volume: Volume,
}

/// A program that has put an icon next to the clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    pub name: String,
    pub exe: String,
    /// What to start, so that it shows its window.
    pub open: String,
}

/// Something that the system told us.
#[derive(Debug, Clone, PartialEq)]
pub enum Fact {
    /// `None` on a PC without one.
    Battery(Option<Battery>),
    Connection(Connection),
    Radios(Radios),
    /// `None` if Windows doesn't let us see them.
    Networks(Option<Vec<Network>>),
    Devices(Vec<Device>),
    /// In percent. `None` if the screen can't do it.
    Brightness(Option<u8>),
    Sounds {
        output: Option<String>,
        apps: Vec<AppSound>,
    },
    Background(Vec<Background>),
    /// `None` if Windows doesn't let us see them.
    News(Option<Vec<crate::day::News>>),
    Load(Load),
    /// Or why there is none.
    Weather(Result<Weather, String>),
    /// The answers to `SystemRequest::Zones`, in the same order.
    Zones(Vec<Option<crate::cities::Local>>),
}

/// Work for the thread that talks to the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemRequest {
    /// Everything on the first page.
    Look,
    Networks,
    Devices,
    Background,
    Wifi(bool),
    Bluetooth(bool),
    /// By the name of a saved network.
    Connect(String),
    Brightness(u8),
    /// Ends all processes of this program.
    End(String),
    News,
    Dismiss(Vec<u32>),
    /// How busy the PC was since the last question.
    Load,
    Weather(WeatherWish),
    /// The time in these time zones. An empty name is the PC's own.
    Zones(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    #[default]
    Main,
    Wifi,
    Bluetooth,
    Sound,
    Background,
}

pub const WIDTH: f32 = 372.0;
const EDGE: f32 = 14.0;
const TILE: (f32, f32) = ((WIDTH - 2.0 * EDGE - 8.0) / 2.0, 58.0);
/// Three rows with a gap between them.
const TILES: f32 = EDGE + 3.0 * TILE.1 + 2.0 * 8.0;
const SLIDER: f32 = 38.0;
const LINE: f32 = 32.0;
const ICONS: f32 = 46.0;
const FOOT: f32 = 46.0;
const HEAD: f32 = 52.0;
const ROW: f32 = 44.0;
const SOUND: f32 = 54.0;
/// Rows on a page before it has to be scrolled.
const ROWS: usize = 7;
/// Icons of background programs on the first page.
const MOST_ICONS: usize = 7;

#[derive(Debug, Default)]
pub struct Quick {
    pub battery: Option<Battery>,
    pub connection: Connection,
    radios: Radios,
    networks: Option<Vec<Network>>,
    devices: Vec<Device>,
    brightness: Option<u8>,
    output: Option<String>,
    sounds: Vec<AppSound>,
    background: Vec<Background>,
    /// The pill and the notifications stay calm.
    pub quiet: bool,
    /// The clipboard history is on, so there is a button for it.
    pub clips: bool,
    /// The one from the settings, for its tile.
    pub theme: Theme,
    /// Until this is switched off or the bar ends, the screen stays on.
    awake: bool,
    page: Page,
    top: usize,
    /// This program ends with the next click.
    ending: Option<usize>,
}

/// The pictures of programs, by their path.
pub type Pictures = HashMap<String, Option<ImageId>>;

/// Windows lists a network once for each access point and once more if it is
/// saved. This leaves one line for each name, with the useful ones first.
pub fn tidy(found: Vec<Network>) -> Vec<Network> {
    let mut networks: Vec<Network> = Vec::new();
    for new in found.into_iter().filter(|n| !n.name.trim().is_empty()) {
        match networks.iter_mut().find(|n| n.name == new.name) {
            Some(old) => {
                old.bars = old.bars.max(new.bars);
                old.connected |= new.connected;
                old.profile = old.profile.take().or(new.profile);
            }
            None => networks.push(new),
        }
    }
    networks.sort_by_key(|n| (!n.connected, n.profile.is_none(), 4 - n.bars.min(4)));
    networks
}

impl Quick {
    /// The user keeps the screen on.
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    pub fn learn(&mut self, fact: Fact) {
        match fact {
            Fact::Battery(battery) => self.battery = battery,
            Fact::Connection(connection) => self.connection = connection,
            Fact::Radios(radios) => self.radios = radios,
            Fact::Networks(networks) => self.networks = networks,
            Fact::Devices(devices) => self.devices = devices,
            Fact::Brightness(brightness) => self.brightness = brightness,
            Fact::Sounds { output, apps } => (self.output, self.sounds) = (output, apps),
            Fact::Background(programs) => {
                self.ending = None;
                self.background = programs;
            }
            Fact::News(_) | Fact::Load(_) | Fact::Weather(_) | Fact::Zones(_) => {}
        }
        self.top = self.top.min(self.rows().saturating_sub(ROWS));
    }

    pub fn opened(&mut self) {
        self.go(Page::Main);
    }

    fn go(&mut self, page: Page) {
        (self.page, self.top, self.ending) = (page, 0, None);
    }

    /// Lines on the current page.
    fn rows(&self) -> usize {
        match self.page {
            Page::Main => 0,
            Page::Wifi => self.networks.as_ref().map_or(0, Vec::len),
            Page::Bluetooth => self.devices.len(),
            Page::Sound => self.sounds.len(),
            Page::Background => self.background.len(),
        }
    }

    pub fn scroll(&mut self, rows: i32) -> bool {
        let last = self.rows().saturating_sub(ROWS);
        let top = self.top.saturating_add_signed(-rows as isize).min(last);
        std::mem::replace(&mut self.top, top) != top
    }

    pub fn size(&self) -> (f32, f32) {
        let height = match self.page {
            Page::Main => {
                let brightness = if self.brightness.is_some() { SLIDER } else { 0.0 };
                let icons = if self.background.is_empty() { 0.0 } else { ICONS };
                TILES + 12.0 + brightness + SLIDER + LINE + icons + FOOT
            }
            page => {
                let row = if page == Page::Sound { SOUND } else { ROW };
                HEAD + self.rows().clamp(1, ROWS) as f32 * row + FOOT + 6.0
            }
        };
        (WIDTH, height)
    }

    /// The programs whose pictures are shown.
    pub fn wants(&self) -> Vec<String> {
        let background = self.background.iter().map(|b| &b.exe);
        let sounds = self.sounds.iter().map(|s| &s.exe);
        background.chain(sounds).filter(|e| !e.is_empty()).cloned().collect()
    }

    pub fn act(&mut self, hit: &Hit) -> Vec<Command> {
        let ask = |request| vec![Command::System(request)];
        match hit {
            Hit::Page(page) => {
                self.go(*page);
                match page {
                    Page::Wifi => ask(SystemRequest::Networks),
                    Page::Bluetooth => ask(SystemRequest::Devices),
                    _ => vec![],
                }
            }
            Hit::Quiet => {
                self.quiet = !self.quiet;
                vec![]
            }
            Hit::Awake => {
                self.awake = !self.awake;
                vec![Command::KeepAwake(self.awake)]
            }
            // The switch moves at once. The system's answer corrects it.
            Hit::Wifi => match &mut self.radios.wifi {
                Some(on) => {
                    *on = !*on;
                    ask(SystemRequest::Wifi(*on))
                }
                None => vec![],
            },
            Hit::Bluetooth => match &mut self.radios.bluetooth {
                Some(on) => {
                    *on = !*on;
                    ask(SystemRequest::Bluetooth(*on))
                }
                None => vec![],
            },
            Hit::Network(index) => {
                let known = self.networks.as_ref().and_then(|n| n.get(*index));
                let profile = known.filter(|n| !n.connected).and_then(|n| n.profile.clone());
                profile.map(|p| Command::System(SystemRequest::Connect(p))).into_iter().collect()
            }
            Hit::AppMute(index) => match self.sounds.get_mut(*index) {
                Some(app) => {
                    app.volume.muted = !app.volume.muted;
                    let (exe, on) = (app.exe.clone(), app.volume.muted);
                    vec![Command::Sound(SoundRequest::AppMute(exe, on))]
                }
                None => vec![],
            },
            Hit::EndProgram(index) if self.ending == Some(*index) => {
                self.ending = None;
                let exe = self.background.get(*index).map(|b| b.exe.clone());
                exe.map(|e| Command::System(SystemRequest::End(e))).into_iter().collect()
            }
            Hit::EndProgram(index) => {
                self.ending = Some(*index);
                vec![]
            }
            _ => vec![],
        }
    }

    /// The program behind an icon or a row.
    pub fn program(&self, index: usize) -> Option<&Background> {
        self.background.get(index)
    }

    pub fn slide(&mut self, hit: &Hit, value: f32) -> Vec<Command> {
        match hit {
            Hit::Brightness => {
                // Black would leave you without a way back.
                let percent = (value * 100.0).round().max(1.0) as u8;
                if self.brightness.replace(percent) == Some(percent) {
                    return vec![];
                }
                vec![Command::System(SystemRequest::Brightness(percent))]
            }
            Hit::AppVolume(index) => {
                let Some(app) = self.sounds.get_mut(*index) else { return vec![] };
                let level = (value * 100.0).round() / 100.0;
                if app.volume.level == level && !app.volume.muted {
                    return vec![];
                }
                app.volume = Volume { level, muted: false };
                vec![Command::Sound(SoundRequest::AppVolume(app.exe.clone(), level))]
            }
            _ => vec![],
        }
    }

    pub fn panel(&self, canvas: &mut Canvas, volume: Option<Volume>, pictures: &Pictures) {
        match self.page {
            Page::Main => self.main(canvas, volume, pictures),
            Page::Wifi => self.wifi(canvas),
            Page::Bluetooth => self.bluetooth(canvas),
            Page::Sound => self.sound(canvas, pictures),
            Page::Background => self.programs(canvas, pictures),
        }
    }

    fn main(&self, canvas: &mut Canvas, volume: Option<Volume>, pictures: &Pictures) {
        let palette = canvas.palette;
        let wifi = match (&self.connection, self.radios.wifi) {
            (Connection::Wifi { name, .. }, _) => name.as_str(),
            (Connection::Cable, _) => "Connected by cable",
            (_, Some(false)) => "Off",
            (_, None) => "Not available",
            _ => "Not connected",
        };
        let on = self.radios.wifi == Some(true);
        let glyph = if on { Glyph::Wifi } else { Glyph::WifiOff };
        tile(canvas, 0, 0, (Hit::Wifi, Hit::Page(Page::Wifi)), glyph, "Wi-Fi", wifi, on);

        let connected = self.devices.iter().find(|d| d.connected).map(|d| d.name.as_str());
        let bluetooth = match self.radios.bluetooth {
            Some(true) => connected.unwrap_or("On"),
            Some(false) => "Off",
            None => "Not available",
        };
        let on = self.radios.bluetooth == Some(true);
        let hits = (Hit::Bluetooth, Hit::Page(Page::Bluetooth));
        tile(canvas, 1, 0, hits, Glyph::Bluetooth, "Bluetooth", bluetooth, on);

        let quiet = if self.quiet { "On" } else { "Off" };
        tile(canvas, 0, 1, (Hit::Quiet, Hit::Quiet), Glyph::Moon, "Quiet", quiet, self.quiet);
        let night = Hit::Setting("ms-settings:nightlight");
        let hits = (night.clone(), night);
        tile(canvas, 1, 1, hits, Glyph::Sun, "Night light", "In Windows settings", false);
        let awake = if self.awake { "The screen stays on" } else { "Off" };
        let hits = (Hit::Awake, Hit::Awake);
        tile(canvas, 0, 2, hits, Glyph::Cup, "Keep awake", awake, self.awake);
        // The circle puts on the next one, and the words lead to the whole list.
        let hits = (Hit::NextTheme, Hit::Setup);
        tile(canvas, 1, 2, hits, Glyph::Drop, "Theme", self.theme.name(), false);

        let mut y = TILES + 12.0;
        let percent = |canvas: &mut Canvas, id: &str, y: f32, value: f32| {
            let place = canvas.at(WIDTH - EDGE - 36.0, y + 9.0, 34.0, 20.0);
            let text = format!("{:.0}", value * 100.0);
            canvas.text(id, place, &text, 12.0, false, Align::Right, canvas.palette.muted);
        };
        if let Some(brightness) = self.brightness {
            let value = f32::from(brightness) / 100.0;
            let sign = canvas.at(EDGE + 7.0, y + 9.0, 20.0, 20.0);
            canvas.glyph("sun", sign, Glyph::Sun, palette.text);
            let line = canvas.at(EDGE + 40.0, y + 10.0, WIDTH - 2.0 * EDGE - 84.0, 18.0);
            canvas.slider(Hit::Brightness, line, value, true);
            percent(canvas, "brightness", y, value);
            y += SLIDER;
        }
        let known = volume.is_some();
        let volume = volume.unwrap_or(Volume { level: 0.0, muted: true });
        let button = canvas.at(EDGE, y + 2.0, 34.0, 34.0);
        canvas.button(Hit::Mute, button, speaker(volume), known);
        let line = canvas.at(EDGE + 40.0, y + 10.0, WIDTH - 2.0 * EDGE - 84.0, 18.0);
        let level = if volume.muted { 0.0 } else { volume.level };
        canvas.slider(Hit::Volume, line, level, known);
        percent(canvas, "volume", y, volume.level);
        y += SLIDER;

        let output = self.output.as_deref().unwrap_or("No sound output");
        let line = canvas.at(EDGE, y, WIDTH - 2.0 * EDGE, LINE - 4.0);
        link(canvas, Hit::Page(Page::Sound), line, 40.0, output);
        y += LINE;

        if !self.background.is_empty() {
            let edge = canvas.at(EDGE + 6.0, y + 1.0, WIDTH - 2.0 * EDGE - 12.0, 1.0);
            canvas.fill("edge", edge, 0.5, palette.text.alpha(0.12));
            for (index, program) in self.background.iter().take(MOST_ICONS).enumerate() {
                let place = canvas.at(EDGE + 2.0 + index as f32 * 42.0, y + 6.0, 36.0, 36.0);
                let hit = Hit::Program(index);
                if canvas.is_over(&hit) {
                    canvas.fill("program light", place, 10.0, palette.lift);
                }
                let icon = place.centered(24.0, 24.0);
                picture(canvas, pictures, &program.exe, &program.name, icon);
                canvas.hit(place, hit);
            }
            let more = canvas.at(WIDTH - EDGE - 34.0, y + 7.0, 34.0, 34.0);
            canvas.button(Hit::Page(Page::Background), more, Glyph::Right, true);
            y += ICONS;
        }

        let over = (0..MOST_ICONS).find(|i| canvas.is_over(&Hit::Program(*i)));
        let place = canvas.at(EDGE + 8.0, y + 6.0, WIDTH - 130.0, 32.0);
        let (text, left) = match (over.and_then(|i| self.background.get(i)), self.battery) {
            (Some(program), _) => (program.name.clone(), 0.0),
            (None, Some(battery)) => {
                let sign = DipRect { width: 28.0, ..place };
                battery.nodes("foot", sign.centered(26.0, 13.0), palette, &mut canvas.nodes);
                (battery.text(), 38.0)
            }
            (None, None) => (String::new(), 0.0),
        };
        let place = DipRect { x: place.x + left, width: place.width - left, ..place };
        canvas.text("foot text", place, &text, 12.0, false, Align::Left, palette.muted);
        let gear = canvas.at(WIDTH - EDGE - 34.0, y + 5.0, 34.0, 34.0);
        canvas.button(Hit::Setup, gear, Glyph::Gear, true);
        if self.clips {
            let clips = canvas.at(WIDTH - EDGE - 70.0, y + 5.0, 34.0, 34.0);
            canvas.button(Hit::Clips, clips, Glyph::Clip, true);
        }
    }

    fn head(&self, canvas: &mut Canvas, title: &str, switch: Option<(Hit, bool)>) {
        let back = canvas.at(EDGE - 4.0, 10.0, 34.0, 34.0);
        canvas.button(Hit::Page(Page::Main), back, Glyph::Left, true);
        let place = canvas.at(EDGE + 36.0, 11.0, 220.0, 32.0);
        canvas.text(("title", title), place, title, 15.0, true, Align::Left, canvas.palette.text);
        if let Some((hit, on)) = switch {
            let place = canvas.at(WIDTH - EDGE - 46.0, 16.0, 42.0, 22.0);
            canvas.switch(hit, place, on);
        }
    }

    /// The chip at the end of a page, and the mark for scrolling.
    fn foot(&self, canvas: &mut Canvas, hit: Hit, label: &str) {
        let height = canvas.rect.height;
        let width = canvas.measure.width(label, 12.5, true) + 28.0;
        let chip = canvas.at(EDGE, height - FOOT + 4.0, width, 32.0);
        canvas.chip(hit, chip, label, false);
        let rows = self.rows();
        if rows > ROWS {
            let whole = height - HEAD - FOOT - 6.0;
            let part = ROWS as f32 / rows as f32;
            let y = HEAD + whole * self.top as f32 / rows as f32;
            let bar = canvas.at(WIDTH - 7.0, y, 4.0, whole * part);
            canvas.fill("scroll bar", bar, 2.0, canvas.palette.text.alpha(0.22));
        }
    }

    fn nothing(&self, canvas: &mut Canvas, text: &str) {
        let place = canvas.at(EDGE + 8.0, HEAD, WIDTH - 2.0 * EDGE - 16.0, ROW);
        let color = canvas.palette.muted;
        canvas.text(("nothing", text), place, text, 12.5, false, Align::Left, color);
    }

    fn wifi(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        let on = self.radios.wifi == Some(true);
        self.head(canvas, "Wi-Fi", self.radios.wifi.map(|on| (Hit::Wifi, on)));
        let networks = self.networks.as_deref().unwrap_or_default();
        match (&self.networks, on) {
            (_, false) => self.nothing(canvas, "Wi-Fi is off"),
            (None, _) => self.nothing(canvas, "Windows shows networks only with location access"),
            (Some(list), _) if list.is_empty() => self.nothing(canvas, "Looking for networks"),
            _ => {}
        }
        for (line, (index, network)) in
            networks.iter().enumerate().skip(self.top).take(ROWS).enumerate()
        {
            let known = network.connected || network.profile.is_some();
            let hit =
                if known { Hit::Network(index) } else { Hit::Setting("ms-availablenetworks:") };
            let place =
                canvas.at(EDGE - 4.0, HEAD + line as f32 * ROW, WIDTH - 2.0 * EDGE + 8.0, ROW);
            if canvas.is_over(&hit) && known {
                canvas.fill("light", place.centered(place.width, ROW - 4.0), 12.0, palette.lift);
            }
            let sign = DipRect { width: 40.0, ..place }.centered(20.0, 20.0);
            let color = if network.connected { palette.accent } else { palette.text };
            canvas.glyph(("bars", index), sign, bars(network.bars), color);
            let name = DipRect { x: place.x + 44.0, width: place.width - 160.0, ..place };
            let id = ("network", &network.name);
            canvas.text(id, name, &network.name, 13.5, known, Align::Left, palette.text);
            let note = match (network.connected, known) {
                (true, _) => "Connected",
                (_, true) => "Saved",
                _ => "In Windows settings",
            };
            let note_place = DipRect { width: place.width - 10.0, ..place };
            let id = ("note", &network.name);
            canvas.text(id, note_place, note, 11.5, false, Align::Right, palette.muted);
            canvas.hit(place, hit);
        }
        self.foot(canvas, Hit::Setting("ms-settings:network-wifi"), "Wi-Fi settings");
    }

    fn bluetooth(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        self.head(canvas, "Bluetooth", self.radios.bluetooth.map(|on| (Hit::Bluetooth, on)));
        if self.radios.bluetooth != Some(true) {
            self.nothing(canvas, "Bluetooth is off");
        } else if self.devices.is_empty() {
            self.nothing(canvas, "No paired devices");
        }
        for (line, device) in self.devices.iter().skip(self.top).take(ROWS).enumerate() {
            let place = canvas.at(EDGE, HEAD + line as f32 * ROW, WIDTH - 2.0 * EDGE, ROW);
            let sign = DipRect { width: 32.0, ..place }.centered(20.0, 20.0);
            let color = if device.connected { palette.accent } else { palette.muted };
            canvas.glyph(("sign", &device.name), sign, Glyph::Bluetooth, color);
            let name = DipRect { x: place.x + 40.0, width: place.width - 130.0, ..place };
            let id = ("device", &device.name);
            canvas.text(id, name, &device.name, 13.5, device.connected, Align::Left, palette.text);
            if device.connected {
                let id = ("note", &device.name);
                let place = DipRect { width: place.width - 6.0, ..place };
                canvas.text(id, place, "Connected", 11.5, false, Align::Right, palette.muted);
            }
        }
        self.foot(canvas, Hit::Setting("ms-settings:bluetooth"), "Bluetooth settings");
    }

    fn sound(&self, canvas: &mut Canvas, pictures: &Pictures) {
        let palette = canvas.palette;
        self.head(canvas, self.output.as_deref().unwrap_or("Sound"), None);
        if self.sounds.is_empty() {
            self.nothing(canvas, "No app plays sound");
        }
        for (line, (index, app)) in
            self.sounds.iter().enumerate().skip(self.top).take(ROWS).enumerate()
        {
            let y = HEAD + line as f32 * SOUND;
            let icon = canvas.at(EDGE + 4.0, y + 13.0, 28.0, 28.0);
            if app.exe.is_empty() {
                canvas.glyph("windows", icon.centered(24.0, 24.0), Glyph::Bell, palette.text);
            } else {
                picture(canvas, pictures, &app.exe, &app.name, icon);
            }
            let name = canvas.at(EDGE + 44.0, y + 6.0, 210.0, 20.0);
            canvas.text(("app", &app.exe), name, &app.name, 12.5, false, Align::Left, palette.text);
            let slider = canvas.at(EDGE + 44.0, y + 27.0, WIDTH - 2.0 * EDGE - 88.0, 18.0);
            let level = if app.volume.muted { 0.0 } else { app.volume.level };
            canvas.slider(Hit::AppVolume(index), slider, level, true);
            let mute = canvas.at(WIDTH - EDGE - 34.0, y + 12.0, 32.0, 32.0);
            canvas.button(Hit::AppMute(index), mute, speaker(app.volume), true);
        }
        // Windows has no public way to change the output, so its page has to do.
        self.foot(canvas, Hit::Setting("ms-settings:sound"), "Change the output");
    }

    fn programs(&self, canvas: &mut Canvas, pictures: &Pictures) {
        let palette = canvas.palette;
        self.head(canvas, "In the background", None);
        if self.background.is_empty() {
            self.nothing(canvas, "Nothing runs in the background");
        }
        for (line, (index, program)) in
            self.background.iter().enumerate().skip(self.top).take(ROWS).enumerate()
        {
            let place =
                canvas.at(EDGE - 4.0, HEAD + line as f32 * ROW, WIDTH - 2.0 * EDGE + 8.0, ROW);
            let hit = Hit::Program(index);
            if canvas.is_over(&hit) {
                canvas.fill("light", place.centered(place.width, ROW - 4.0), 12.0, palette.lift);
            }
            canvas.hit(place, hit);
            let icon = DipRect { width: 40.0, ..place }.centered(24.0, 24.0);
            picture(canvas, pictures, &program.exe, &program.name, icon);
            let name = DipRect { x: place.x + 46.0, width: place.width - 130.0, ..place };
            let id = ("program", &program.exe);
            canvas.text(id, name, &program.name, 13.5, false, Align::Left, palette.text);
            let sure = self.ending == Some(index);
            let label = if sure { "Really?" } else { "End" };
            let width = if sure { 74.0 } else { 52.0 };
            let chip =
                DipRect::new(place.x + place.width - width - 8.0, place.y + 8.0, width, 28.0);
            canvas.chip(Hit::EndProgram(index), chip, label, sure);
        }
        let taskbar = Hit::Setting("ms-settings:startupapps");
        self.foot(canvas, taskbar, "Which apps start with Windows");
    }
}

/// A line that leads to another page.
fn link(canvas: &mut Canvas, hit: Hit, place: DipRect, left: f32, text: &str) {
    let palette = canvas.palette;
    if canvas.is_over(&hit) {
        canvas.fill((&hit, "light"), place, 12.0, palette.lift);
    }
    let words = DipRect { x: place.x + left, width: place.width - left - 40.0, ..place };
    canvas.text((&hit, "text"), words, text, 12.5, false, Align::Left, palette.text);
    let arrow = DipRect::new(place.x + place.width - 28.0, place.y, 22.0, place.height);
    canvas.glyph((&hit, "arrow"), arrow.centered(20.0, 20.0), Glyph::Right, palette.muted);
    canvas.hit(place, hit);
}

/// The picture of a program, or its first letter.
fn picture(canvas: &mut Canvas, pictures: &Pictures, exe: &str, name: &str, place: DipRect) {
    match pictures.get(exe).copied().flatten() {
        Some(image) => canvas.cover(("picture", exe), place, image, 0.0),
        None => {
            let palette = canvas.palette;
            canvas.fill(("tile", exe), place, 6.0, palette.lift);
            let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            let size = place.height * 0.5;
            canvas.text(("letter", exe), place, &letter, size, true, Align::Center, palette.text);
        }
    }
}

/// A large button. The circle switches, the rest opens a page.
#[expect(clippy::too_many_arguments, reason = "each one is a plain property of the tile")]
fn tile(
    canvas: &mut Canvas,
    column: usize,
    row: usize,
    (switch, open): (Hit, Hit),
    glyph: Glyph,
    title: &str,
    below: &str,
    on: bool,
) {
    let palette = canvas.palette;
    let x = EDGE + column as f32 * (TILE.0 + 8.0);
    let y = EDGE + row as f32 * (TILE.1 + 8.0);
    let place = canvas.at(x, y, TILE.0, TILE.1);
    let over = canvas.is_over(&switch) || canvas.is_over(&open);
    let back = if over { palette.lift } else { palette.lift.alpha(palette.lift.a * 0.7) };
    canvas.fill((title, "tile"), place, 18.0, back);
    let circle = canvas.at(x + 11.0, y + 11.0, 36.0, 36.0);
    let fill = if on { palette.accent } else { palette.text.alpha(0.12) };
    canvas.fill((title, "circle"), circle, 18.0, fill);
    let color = if on { palette.on_accent } else { palette.text };
    canvas.glyph((title, "glyph"), circle.centered(20.0, 20.0), glyph, color);
    let room = TILE.0 - 62.0;
    let upper = canvas.at(x + 56.0, y + 11.0, room, 18.0);
    canvas.text((title, "title"), upper, title, 12.5, true, Align::Left, palette.text);
    let lower = canvas.at(x + 56.0, y + 29.0, room, 17.0);
    canvas.text((title, "below"), lower, below, 11.0, false, Align::Left, palette.muted);
    canvas.hit(place, open);
    canvas.hit(circle, switch);
}

fn bars(bars: u8) -> Glyph {
    match bars {
        0 | 1 => Glyph::WifiWeak,
        2 => Glyph::WifiHalf,
        _ => Glyph::Wifi,
    }
}

impl Connection {
    pub fn glyph(&self) -> Glyph {
        match self {
            Self::None => Glyph::WifiOff,
            Self::Wifi { bars: count, .. } => bars(*count),
            Self::Cable => Glyph::Cable,
        }
    }
}

impl Battery {
    fn text(self) -> String {
        let time = self.minutes.filter(|_| !self.charging).map(|m| match (m / 60, m % 60) {
            (0, minutes) => format!(", {minutes} min left"),
            (hours, minutes) => format!(", {hours} h {minutes:02} min left"),
        });
        let charging = if self.charging { ", charging" } else { "" };
        let saver = if self.saver { ", saving energy" } else { "" };
        format!("{}%{charging}{}{saver}", self.percent, time.unwrap_or_default())
    }

    /// `place` is twice as wide as high.
    pub fn nodes(self, name: &str, place: DipRect, palette: &Palette, out: &mut Vec<Node>) {
        let mut add = |id: &str, rect, content| {
            out.push(Node::new(NodeId::of(("battery", name, id)), rect, content));
        };
        let body = DipRect { width: place.width - 3.0, ..place };
        let radius = place.height * 0.3;
        let edge = Content::Ring { radius, width: 1.3, color: palette.text.alpha(0.55) };
        add("body", body, edge);
        let nub = DipRect::new(
            body.x + body.width + 0.8,
            place.y + place.height * 0.33,
            1.8,
            place.height * 0.34,
        );
        add("nub", nub, Content::Fill { radius: 0.9, color: palette.text.alpha(0.55) });
        let inner = body.centered(body.width - 4.6, body.height - 4.6);
        let part = f32::from(self.percent.min(100)) / 100.0;
        let width = (inner.width * part).max(2.0);
        let color = match self {
            Self { charging: true, .. } | Self { saver: true, .. } => palette.accent,
            Self { percent: 0..=15, .. } => palette.warning,
            _ => palette.text,
        };
        let radius = (radius - 2.3).max(0.8);
        add("level", DipRect { width, ..inner }, Content::Fill { radius, color });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Touch;
    use crate::frame::Estimate;

    fn full() -> Quick {
        let mut quick = Quick::default();
        let volume = Volume { level: 0.5, muted: false };
        let facts = [
            Fact::Battery(Some(Battery { percent: 80, ..Default::default() })),
            Fact::Connection(Connection::Wifi { name: "Home".into(), bars: 3 }),
            Fact::Radios(Radios { wifi: Some(true), bluetooth: Some(true) }),
            Fact::Networks(Some(
                (0..12)
                    .map(|n| Network {
                        name: format!("Net {n}"),
                        profile: (n < 2).then(|| format!("Net {n}")),
                        bars: 4,
                        connected: n == 0,
                    })
                    .collect(),
            )),
            Fact::Devices(vec![Device { name: "Buds".into(), connected: true }]),
            Fact::Brightness(Some(70)),
            Fact::Sounds {
                output: Some("Speakers".into()),
                apps: vec![AppSound { exe: r"c:\a.exe".into(), name: "A".into(), volume }],
            },
            Fact::Background(vec![Background {
                name: "B".into(),
                exe: r"c:\b.exe".into(),
                open: r"c:\b.exe".into(),
            }]),
        ];
        facts.into_iter().for_each(|f| quick.learn(f));
        quick
    }

    #[test]
    fn everything_fits_into_its_panel_on_every_page() {
        let palette = Palette::sample(true);
        for mut quick in [Quick::default(), full()] {
            for page in [Page::Main, Page::Wifi, Page::Bluetooth, Page::Sound, Page::Background] {
                quick.go(page);
                let (width, height) = quick.size();
                let rect = DipRect::new(50.0, 60.0, width, height);
                let mut canvas =
                    Canvas::new("panel", rect, None, &palette, &Estimate, Touch::default());
                quick.panel(&mut canvas, None, &Pictures::new());
                for node in &canvas.nodes {
                    let r = node.rect;
                    let good = r.x >= rect.x
                        && r.y >= rect.y
                        && r.x + r.width <= rect.x + width + 0.1
                        && r.y + r.height <= rect.y + height + 0.1;
                    assert!(good, "{page:?}: {node:?} in {rect:?}");
                }
                let mut ids: Vec<_> = canvas.nodes.iter().map(|n| n.id.0).collect();
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(ids.len(), canvas.nodes.len(), "{page:?}: an id is used twice");
            }
        }
    }

    #[test]
    fn each_network_has_one_line_and_the_useful_ones_come_first() {
        let network = |name: &str, saved: bool, bars, connected| Network {
            name: name.into(),
            profile: saved.then(|| name.into()),
            bars,
            connected,
        };
        let networks = tidy(vec![
            network("Cafe", false, 4, false),
            network("Home", false, 3, false),
            network("", false, 4, false),
            network("Work", true, 1, false),
            network("Home", true, 2, true),
            network("Next door", false, 1, false),
        ]);
        let names: Vec<_> = networks.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Home", "Work", "Cafe", "Next door"]);
        assert_eq!(networks[0], network("Home", true, 3, true));
    }

    #[test]
    fn switches_answer_at_once() {
        let mut quick = full();
        assert_eq!(quick.act(&Hit::Wifi), [Command::System(SystemRequest::Wifi(false))]);
        assert_eq!(quick.act(&Hit::Wifi), [Command::System(SystemRequest::Wifi(true))]);
        assert_eq!(Quick::default().act(&Hit::Wifi), []);
        let page = quick.act(&Hit::Page(Page::Wifi));
        assert_eq!(page, [Command::System(SystemRequest::Networks)]);
        assert_eq!(quick.act(&Hit::Network(0)), [], "connected already");
        let connect = Command::System(SystemRequest::Connect("Net 1".into()));
        assert_eq!(quick.act(&Hit::Network(1)), [connect]);
        assert_eq!(quick.act(&Hit::Network(5)), [], "not saved");
        assert!(quick.scroll(-3) && quick.scroll(-9) && !quick.scroll(-1));
        assert_eq!(quick.top, 5);
    }

    #[test]
    fn ending_a_program_needs_two_clicks() {
        let mut quick = full();
        assert_eq!(quick.act(&Hit::EndProgram(0)), []);
        let end = Command::System(SystemRequest::End(r"c:\b.exe".into()));
        assert_eq!(quick.act(&Hit::EndProgram(0)), [end]);
        assert_eq!(quick.act(&Hit::EndProgram(0)), []);
        quick.act(&Hit::Page(Page::Main));
        assert_eq!(quick.act(&Hit::EndProgram(0)), [], "asks again after going away");
    }

    #[test]
    fn sliders_send_each_step_once_and_never_black() {
        let mut quick = full();
        let set = |n| vec![Command::System(SystemRequest::Brightness(n))];
        assert_eq!(quick.slide(&Hit::Brightness, 0.0), set(1));
        assert_eq!(quick.slide(&Hit::Brightness, 0.501), set(50));
        assert_eq!(quick.slide(&Hit::Brightness, 0.502), []);
        let sound = Command::Sound(SoundRequest::AppVolume(r"c:\a.exe".into(), 0.25));
        assert_eq!(quick.slide(&Hit::AppVolume(0), 0.25), [sound]);
        assert_eq!(quick.slide(&Hit::AppVolume(3), 0.25), []);
    }

    #[test]
    fn the_battery_says_what_matters() {
        let battery = Battery { percent: 41, minutes: Some(187), ..Default::default() };
        assert_eq!(battery.text(), "41%, 3 h 07 min left");
        assert_eq!(Battery { charging: true, ..battery }.text(), "41%, charging");
        assert_eq!(Battery { minutes: Some(9), ..battery }.text(), "41%, 9 min left");
    }
}
