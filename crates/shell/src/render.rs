//! `--render`: views as PNG files, with your own icons and wallpaper but made-up
//! content, so the pictures don't show what you have open.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use bar_core::apps::{Pin, Relaunch, WindowInfo};
use bar_core::bar::{Bar, ClockText, Target, glass};
use bar_core::canvas::Hit;
use bar_core::cities::Local;
use bar_core::cli::{Mode, ViewName};
use bar_core::color::{Palette, accent_of};
use bar_core::date::Date;
use bar_core::day::News;
use bar_core::frame::{Align, Content, Frame, ImageId, Node, NodeId, Picture};
use bar_core::layout::{DipRect, PixelRect, to_dip};
use bar_core::panel::RecentFile;
use bar_core::pill::{Load, Song, Volume};
use bar_core::quick::{
    AppSound, Background, Battery, Connection, Device, Fact, Network, Page, Radios,
};
use bar_core::screen::Front;
use bar_core::search::{Entry, Usage};
use bar_core::settings::{Group, Settings};
use bar_core::state::{Command, Event, Look, MouseButton, Request, Screen, Setup, State};
use bar_core::style::{Style, StyleName};
use bar_core::theme::Theme;
use bar_core::titles::Can;
use bar_core::update::{Found, Version};
use bar_core::weather::Weather;
use bar_core::web::Engine;
use bar_platform::com::Com;
use bar_platform::{look, monitor, picture, work};
use bar_ui::{Fonts, Surroundings, save_png};

use crate::Outcome;
use crate::paths::Paths;
use crate::sea;

pub fn command(
    paths: &Paths,
    view: ViewName,
    file: &Path,
    style: Option<StyleName>,
    theme: Option<Theme>,
    plain: bool,
    clear: bool,
) -> Outcome {
    let _com = Com::start()?;
    let monitor = monitor::primary().ok_or("there is no monitor")?;
    let fonts = Rc::new(Fonts::new().map_err(|e| format!("fonts: {e}"))?);
    let screen = Screen {
        whole: PixelRect { x: 0, y: 0, ..monitor.whole },
        dpi: monitor.dpi,
        primary: true,
        top: 0,
        bottom: monitor.whole.height,
        owned: true,
        room: true,
    };
    let mut settings = if plain { Settings::default() } else { paths.settings() };
    settings.style = style.unwrap_or(settings.style);
    settings.theme = theme.unwrap_or(settings.theme);

    let background = |width: u32, height: u32| {
        if plain {
            return Some(sea::picture(width, height));
        }
        look::wallpaper().and_then(|f| picture::load_filling(&f, width, height).ok())
    };
    let cover = background(160, 160);
    let accent = match &cover {
        Some(sea) if plain => accent_of(&sea::sample(sea)),
        _ => look::accent(),
    };
    let look = Look { accent, ..look::effects() };
    let pins = if plain { windows_apps() } else { paths.pins() };
    let usage = if plain { made_up_usage() } else { paths.usage() };
    let images = HashMap::new();
    let mut sample = Sample { images, pins, usage, fonts, look, cover, plain, clear };
    let mut frame = Frame::default();
    match view {
        ViewName::Styles | ViewName::Themes => {
            let with = |style, theme| Settings { style, theme, ..settings.clone() };
            let rows: Vec<(&str, Settings)> = if view == ViewName::Styles {
                let named = |s: StyleName| (s.name(), with(s, settings.theme));
                Style::ALL.map(named).into()
            } else {
                Theme::ALL[3..].iter().map(|t| (t.name(), with(settings.style, *t))).collect()
            };
            let last = rows.len() - 1;
            for (row, (name, settings)) in rows.into_iter().enumerate() {
                let up = GAP * (last - row) as f32;
                let palette = settings.theme.palette(look.dark, None, look.accent);
                let nodes = sample.show(ViewName::Bar, settings, screen)?.nodes;
                let id = |id: NodeId| NodeId::of((row, id));
                let raise = |n: Node| {
                    let rect = DipRect { y: n.rect.y - up, ..n.rect };
                    Node { id: id(n.id), rect, ..n }
                };
                frame.nodes.extend(nodes.into_iter().map(raise));
                label(&mut frame, &palette, row, name, screen, up);
            }
        }
        view => frame = sample.show(view, settings, screen)?,
    }

    let (width, height) = (screen.whole.width as u32, screen.whole.height as u32);
    let wallpaper = if clear { None } else { background(width, height) };
    let around = Surroundings {
        wallpaper: wallpaper.as_ref(),
        images: &sample.images,
        dpi: screen.dpi,
        clear,
    };
    let (wide, bottom) =
        (to_dip(screen.whole.width, screen.dpi), to_dip(screen.bottom, screen.dpi));
    let crop = if clear && view == ViewName::Bar {
        // The same size for every style, so one picture can replace another.
        DipRect::new(0.0, bottom - CLEAR, wide, CLEAR)
    } else {
        crop(&frame, wide, bottom)
    };
    save_png(&frame, crop, &around, file).map_err(|e| format!("rendering: {e}"))?;
    Ok(file.display().to_string())
}

/// The part of the screen with something on it, and a bit around it.
fn crop(frame: &Frame, width: f32, bottom: f32) -> DipRect {
    let side = |n: &Node| n.rect.x.min(width - n.rect.x - n.rect.width);
    let left = frame.nodes.iter().map(side).fold(width / 2.0 - 400.0, f32::min);
    let top = frame.nodes.iter().map(|n| n.rect.y).fold(bottom, f32::min);
    let (x, y) = ((left - 40.0).max(0.0).floor(), (top - 40.0).max(0.0).floor());
    DipRect::new(x, y, width - 2.0 * x, bottom - y)
}

/// Height of the bar's picture without a background. A shadow needs some of it.
const CLEAR: f32 = 96.0;

/// Between two bars that are shown below each other.
const GAP: f32 = 116.0;

fn label(frame: &mut Frame, palette: &Palette, row: usize, name: &str, screen: Screen, up: f32) {
    let middle = to_dip(screen.whole.width, screen.dpi) / 2.0;
    let bottom = to_dip(screen.bottom, screen.dpi) - up;
    // Above the bar, where the label of an icon can't be.
    let place = DipRect::new(middle - 330.0, bottom - 104.0, 92.0, 30.0);
    let text = Content::Text {
        text: name.into(),
        size: 15.0,
        bold: true,
        align: Align::Center,
        color: palette.text,
    };
    let back = Content::Glass(glass(palette, 0.9, 10.0));
    for (id, content) in [("tag", back), ("tag text", text)] {
        frame.nodes.push(Node::new(NodeId::of((id, row)), place, content));
    }
}

/// What Start lists in pictures for others: apps that come with Windows.
const PLAIN: [&str; 21] = [
    "Calculator",
    "Calendar",
    "Camera",
    "Character Map",
    "Clock",
    "Command Prompt",
    "Control Panel",
    "File Explorer",
    "Magnifier",
    "Media Player",
    "Narrator",
    "Notepad",
    "Paint",
    "Photos",
    "Settings",
    "Snipping Tool",
    "Sound Recorder",
    "Sticky Notes",
    "Task Manager",
    "Weather",
    "Windows PowerShell",
];

/// The apps that somebody might open most.
fn made_up_usage() -> Usage {
    const OFTEN: [&str; 6] =
        ["File Explorer", "Photos", "Calculator", "Paint", "Command Prompt", "Settings"];
    let mut usage = Usage::default();
    if let Some(Event::Apps(apps)) = work::look_up(Request::Apps) {
        for (name, less) in OFTEN.into_iter().zip(1..) {
            for app in apps.iter().filter(|app| app.name == name) {
                (less..20).for_each(|_| usage.add(&app.open));
            }
        }
    }
    usage
}

/// Programs that every PC has.
fn windows_apps() -> Vec<Pin> {
    let pin = |(name, file): (&str, &str)| {
        let path = format!(r"C:\Windows\System32\{file}.exe");
        Pin { name: name.into(), open: path.clone(), exe: Some(path), ..Pin::default() }
    };
    let all = [
        ("Notepad", "notepad"),
        ("Calculator", "calc"),
        ("Character Map", "charmap"),
        ("Task Manager", "taskmgr"),
    ];
    all.map(pin).into()
}

struct Sample {
    images: HashMap<ImageId, Picture>,
    pins: Vec<Pin>,
    usage: Usage,
    fonts: Rc<Fonts>,
    look: Look,
    /// A part of the wallpaper, in place of an album's picture.
    cover: Option<Picture>,
    plain: bool,
    clear: bool,
}

/// Ids are given in the order of the pins, and this one is the second.
const FOLDER: u64 = 2;

/// Puts five of the pins into a folder.
fn with_folder(pins: &[Pin]) -> Vec<Pin> {
    let count = pins.len();
    let (first, rest) = (count.min(1), count.min(6));
    let mut all = pins[..first].to_vec();
    all.push(Pin::folder("School", pins[first..rest].to_vec()));
    all.extend_from_slice(&pins[rest..]);
    all
}

impl Sample {
    /// Plays through the real state machine, like a user would.
    fn show(
        &mut self,
        view: ViewName,
        settings: Settings,
        screen: Screen,
    ) -> Result<Frame, String> {
        let settings = Settings {
            clipboard: view == ViewName::Clips || settings.clipboard,
            load: view == ViewName::Load || settings.load,
            top_strip: matches!(view, ViewName::Top | ViewName::Desk),
            weather: matches!(view, ViewName::Day | ViewName::Extras | ViewName::Desk),
            weather_place: "Reykjavik".into(),
            title_buttons: view == ViewName::Titles,
            web: if view == ViewName::Timer { Engine::DuckDuckGo } else { settings.web },
            ..settings
        };
        let (mut state, first) = State::new(Setup {
            mode: Mode::Try,
            trial: view == ViewName::Prompt,
            can_undo: view == ViewName::Prompt,
            settings,
            pins: match view {
                ViewName::Folder => with_folder(&self.pins),
                _ => self.pins.clone(),
            },
            usage: self.usage.clone(),
            note: String::new(),
            look: self.look,
            clock: ClockText {
                time: "17:03".into(),
                date: "Sat 26 Dec".into(),
                today: Date::new(2026, 12, 26),
                first_weekday: look::clock().first_weekday,
            },
            battery: Fact::Battery(Some(Battery {
                percent: 76,
                minutes: Some(222),
                ..Default::default()
            })),
            screens: vec![screen],
            updates: Default::default(),
            measure: self.fonts.clone(),
        });
        self.carry_out(&mut state, first);
        // Two of the pins are open, and one more app.
        let mut windows: Vec<_> = self
            .pins
            .iter()
            .take(2)
            .zip(1..)
            .map(|(pin, handle)| {
                window(handle, pin.exe.clone().unwrap_or_default(), pin.app_id.clone())
            })
            .collect();
        windows.push(window(9, r"C:\Windows\explorer.exe".into(), None));
        if view == ViewName::Profile {
            windows[1].relaunch = Some(Relaunch {
                command: r#""C:\b.exe" --profile-directory="Profile 1""#.into(),
                name: "Work - Browser".into(),
                icon: None,
            });
        }
        if matches!(view, ViewName::Folder | ViewName::Badges) {
            // The way in which chat apps count.
            windows[0].title = "(3) Messages".into();
        }
        let can = Can { minimize: true, maximize: true };
        let left = screen.whole.width / 2;
        let buttons = PixelRect { x: left, y: 200, width: 172, height: 38 };
        let events = [
            Event::Windows(windows),
            Event::Front(Front { window: 2, buttons, can, ..Default::default() }),
            Event::Song(Some(Song {
                title: "Low tide in the morning".into(),
                artist: "A made-up band".into(),
                playing: true,
                can_skip: true,
                can_go_back: true,
                can_seek: true,
                position: 74.0,
                length: 215.0,
            })),
            Event::Cover(self.cover.clone()),
            Event::Volume { volume: Volume { level: 0.62, muted: false }, flash: false },
        ];
        for event in events.into_iter().chain(self.facts().map(Event::Fact)) {
            // The numbers have their place while nothing plays.
            if view == ViewName::Load && matches!(event, Event::Song(_)) {
                continue;
            }
            let commands = state.handle(event, 0);
            self.carry_out(&mut state, commands);
        }
        // Ids are given in the order of the pins.
        let place = |state: &State, app| {
            let frame = state.view(0)?.frame;
            let icon = frame.nodes.into_iter().find(|n| n.id == Bar::icon_id(app))?.rect;
            Some((icon.x + icon.width / 2.0, icon.y + icon.height / 2.0))
        };
        if view == ViewName::Folder {
            let folder = state.place_of(0, Target::App(FOLDER)).ok_or("there is no folder")?;
            self.click(&mut state, folder);
            let app = state.place_in_panel(&Hit::App(FOLDER + 2)).ok_or("there is no app")?;
            let (x, y) = (app.x + app.width / 2.0, app.y + app.height / 2.0);
            state.handle(Event::Moved { screen: 0, x, y }, 0);
        } else if view == ViewName::Badges {
            let (x, y) = place(&state, 2).ok_or("there is no app to point at")?;
            state.handle(Event::Moved { screen: 0, x, y }, 0);
            let volume = Some(Volume { level: 0.35, muted: false });
            state.handle(Event::AppVolume { app: 2, volume }, 0);
        } else if view == ViewName::Order {
            let (x, y) = place(&state, 1).ok_or("there is no app to pull")?;
            let button = MouseButton::Left;
            state.handle(Event::Pressed { screen: 0, x, y, button }, 0);
            state.handle(Event::Moved { screen: 0, x: x + 62.0, y }, 0);
        } else if matches!(view, ViewName::Menu | ViewName::Profile) {
            let (x, y) = place(&state, 2).ok_or("there is no app to click on")?;
            let button = MouseButton::Right;
            state.handle(Event::Pressed { screen: 0, x, y, button }, 0);
            state.handle(Event::Released { screen: 0, x, y, button }, 0);
            let file = |name: &str| RecentFile { name: name.into(), path: name.into() };
            let files = ["Physics notes.pdf", "Holiday plan.html", "Timetable.pdf"].map(file);
            state.handle(Event::Recent { app: 2, files: files.into() }, 0);
            state.handle(Event::Moved { screen: 0, x, y: y - 190.0 }, 0);
        } else if view == ViewName::Update {
            let new = Version::parse("9.9.9").expect("three numbers");
            state.handle(Event::Update(Found::Ready(new)), 0);
        } else if view == ViewName::Preview {
            let (x, y) = place(&state, 2).ok_or("there is no app to point at")?;
            state.handle(Event::Moved { screen: 0, x, y }, 0);
            state.handle(Event::Waited, 0);
        } else if view == ViewName::Top {
            let name = state.place_of(0, Target::Window).ok_or("there is no window")?;
            self.click(&mut state, name);
        } else if view == ViewName::Titles {
            let (x, y) = (to_dip(screen.whole.width / 2 + 145, screen.dpi), 170.0);
            state.handle(Event::Moved { screen: 0, x, y }, 0);
        } else if view == ViewName::Note {
            let x = to_dip(screen.whole.width, screen.dpi) - 2.0;
            let y = to_dip(screen.whole.height, screen.dpi) - 2.0;
            for _ in 0..2 {
                self.click(&mut state, DipRect::new(x, y, 1.0, 1.0));
                state.handle(Event::Moved { screen: 0, x, y }, 0);
                if state.typing_place() != (0, 0) {
                    break;
                }
            }
            let text = "Things for the trip\n- charger and the long cable\n- tickets are in the \
                        blue folder, and the seats are 14A and 14B\n\nAsk about the timetable";
            state.handle(Event::Typed(text.into()), 0);
        } else if view == ViewName::Windows {
            state.handle(Event::Overview, 0);
        } else if view == ViewName::Clips {
            let texts = [
                "Meet at the harbour at 9:20, platform side",
                "https://example.com/a-rather-long-address/with/many/parts/that/needs/two/lines",
                "Low tide in the morning",
                "fn main() {\n    println!(\"hello\");\n}",
            ];
            for text in texts {
                state.handle(Event::Clip(text.into()), 0);
            }
            state.handle(Event::ClipsKey, 0);
        } else if let Some(page) = match view {
            ViewName::Settings => Some(Group::Look),
            ViewName::Extras => Some(Group::Extras),
            ViewName::Web => Some(Group::Start),
            ViewName::Shortcuts => Some(Group::Keys),
            ViewName::BarPage => Some(Group::Bar),
            _ => None,
        } {
            let status = state.place_of(0, Target::Status).ok_or("there is no status")?;
            self.click(&mut state, status);
            for hit in [Hit::Setup, Hit::Group(page)] {
                let place = state.place_in_panel(&hit).ok_or("there is no such button")?;
                self.click(&mut state, place);
            }
            state.handle(Event::Gone, 0);
        } else if let Some(target) = match view {
            ViewName::Pill => Some(Target::Pill),
            ViewName::Quick | ViewName::Wifi | ViewName::Sounds => Some(Target::Status),
            ViewName::Day => Some(Target::Clock),
            _ => None,
        } {
            let place = state.place_of(0, target).ok_or("there is nothing to click on")?;
            self.click(&mut state, place);
            let page = match view {
                ViewName::Wifi => Some(Page::Wifi),
                ViewName::Sounds => Some(Page::Sound),
                _ => None,
            };
            if let Some(page) = page {
                let place =
                    state.place_in_panel(&Hit::Page(page)).ok_or("there is no such page")?;
                self.click(&mut state, place);
            }
            state.handle(Event::Gone, 0);
        } else if let Some(text) = match view {
            ViewName::Start | ViewName::AppMenu => Some(""),
            ViewName::Search => Some("no"),
            ViewName::Timer => Some("timer 25"),
            ViewName::Units => Some("5 ft 10 in to cm"),
            _ => None,
        } {
            let commands = state.handle(Event::StartKey, 0);
            self.carry_out(&mut state, commands);
            if !text.is_empty() {
                let commands = state.handle(Event::Typed(text.into()), 0);
                self.carry_out(&mut state, commands);
            }
            if view == ViewName::AppMenu {
                let app = state.place_in_panel(&Hit::Entry(4)).ok_or("there is no app")?;
                let (x, y) = (app.x + app.width / 2.0, app.y + app.height / 2.0);
                let button = MouseButton::Right;
                state.handle(Event::Pressed { screen: 0, x, y, button }, 0);
                state.handle(Event::Released { screen: 0, x, y, button }, 0);
                state.handle(Event::Moved { screen: 0, x: x + 40.0, y: y + 85.0 }, 0);
            }
        } else if view == ViewName::Bar
            && !self.clear
            && let Some((x, y)) = place(&state, 3)
        {
            state.handle(Event::Moved { screen: 0, x, y }, 0);
        }
        let mut frame = state.view(0).map(|v| v.frame).ok_or("nothing to show")?;
        if view == ViewName::Desk
            && let Some((_, desk)) = state.desk()
        {
            frame.nodes.splice(0..0, desk.nodes);
        }
        Ok(frame)
    }

    fn click(&mut self, state: &mut State, place: DipRect) {
        // The right part, because tiles have a switch on the left.
        let (x, y) = (place.x + place.width * 0.7, place.y + place.height / 2.0);
        let button = MouseButton::Left;
        for event in [
            Event::Pressed { screen: 0, x, y, button },
            Event::Released { screen: 0, x, y, button },
        ] {
            let commands = state.handle(event, 0);
            self.carry_out(state, commands);
        }
    }

    /// Made-up networks, sounds and notifications.
    fn facts(&self) -> [Fact; 11] {
        let exe = |n: usize| self.pins.get(n).and_then(|p| p.exe.clone()).unwrap_or_default();
        let network = |name: &str, saved: bool, bars, connected| Network {
            name: name.into(),
            profile: saved.then(|| name.into()),
            bars,
            connected,
        };
        let sound = |n, name: &str, level, muted| AppSound {
            exe: exe(n),
            name: name.into(),
            volume: Volume { level, muted },
        };
        let program = |n, name: &str| Background { name: name.into(), exe: exe(n), open: exe(n) };
        let news = |id, n: usize, title: &str, text: &str, time: &str| News {
            id,
            app: "An app".into(),
            open: Some(exe(n)),
            title: title.into(),
            text: text.into(),
            time: time.into(),
        };
        [
            Fact::Load(Load { processor: 12, memory: 47, down: 2_300_000 }),
            Fact::Zones(vec![
                local("Greenwich Standard Time", 26, 17, 0),
                local("GMT Standard Time", 26, 17, 0),
                local("Eastern Standard Time", 26, 12, -5),
                local("Arabian Standard Time", 26, 21, 4),
                local("Tokyo Standard Time", 27, 2, 9),
            ]),
            Fact::Weather(Ok(Weather {
                place: "Reykjavik".into(),
                degrees: 3.2,
                high: 5.1,
                low: -0.6,
                code: 61,
                day: true,
                sunrise: "11:22".into(),
                sunset: "15:33".into(),
            })),
            Fact::Connection(Connection::Wifi { name: "Harbour".into(), bars: 3 }),
            Fact::Radios(Radios { wifi: Some(true), bluetooth: Some(true) }),
            Fact::Networks(Some(vec![
                network("Harbour", true, 3, true),
                network("Harbour guests", true, 3, false),
                network("Lighthouse", false, 2, false),
                network("Boat 12", false, 1, false),
            ])),
            Fact::Devices(vec![Device { name: "Headphones".into(), connected: true }]),
            Fact::Brightness(Some(70)),
            Fact::Sounds {
                output: Some("Speakers (built in)".into()),
                apps: vec![
                    sound(0, "First app", 0.8, false),
                    sound(1, "Second app", 0.35, false),
                    sound(2, "Third app", 0.6, true),
                    AppSound {
                        exe: String::new(),
                        name: "Windows sounds".into(),
                        volume: Volume { level: 0.5, muted: false },
                    },
                ],
            },
            Fact::Background(vec![
                program(0, "First app"),
                program(1, "Second app"),
                program(2, "Third app"),
            ]),
            Fact::News(Some(vec![
                news(9, 0, "Marta", "The ferry leaves at 9:40, so be there by 9:20.", "16:58"),
                news(8, 1, "Download finished", "Sea chart 2026.pdf", "14:12"),
                news(7, 2, "Reminder", "Water the plants", "25 Dec"),
            ])),
        ]
    }

    fn carry_out(&mut self, state: &mut State, commands: Vec<Command>) {
        for command in commands {
            match command {
                // Your own file names stay out of the pictures.
                Command::Ask(Request::Find(text)) => {
                    let file = |name: &str, folder| {
                        Entry::file(name.into(), format!(r"C:\Users\You\Documents\{name}"), folder)
                    };
                    let files =
                        vec![file("Notes for the trip.txt", false), file("North coast", true)];
                    let more = state.handle(Event::Found { text, files }, 0);
                    self.carry_out(state, more);
                }
                Command::Ask(request) => {
                    if let Some(mut answer) = work::look_up(request) {
                        if let Event::Apps(apps) = &mut answer
                            && self.plain
                        {
                            apps.retain(|app| PLAIN.contains(&app.name.as_str()));
                        }
                        let more = state.handle(answer, 0);
                        self.carry_out(state, more);
                    }
                }
                Command::Image { id, picture, .. } => {
                    self.images.insert(id, picture);
                }
                _ => {}
            }
        }
    }
}

/// The time in a zone at 17:03 UTC.
fn local(zone: &str, day: u8, hour: u16, offset: i32) -> Option<Local> {
    let (time, minutes) = (format!("{hour:02}:03"), hour * 60 + 3);
    let date = Date::new(2026, 12, day);
    Some(Local { zone: zone.into(), time, date, minutes, offset: offset * 60 })
}

fn window(handle: isize, exe: String, app_id: Option<String>) -> WindowInfo {
    let title = "A window with a rather long title that doesn't fit into the menu".into();
    WindowInfo {
        handle,
        title,
        app_id,
        relaunch: None,
        exe,
        minimized: false,
        full: None,
        calling: false,
    }
}
