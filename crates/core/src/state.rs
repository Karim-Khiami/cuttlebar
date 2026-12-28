//! The main process: events go in, commands come out.
//!
//! Nothing here calls Windows. The shell carries out the commands and asks for
//! a new picture with `view`.

use std::collections::HashMap;
use std::rc::Rc;

use crate::apps::{
    App, Apps, ClickAction, Launch, Pin, WindowInfo, click, move_pin, replace_pin, unpin,
    unwrap_pin, wrap_pin,
};
use crate::bar::{Area, Bar, BarContent, ClockText, Label, Pointer, STRIP, Status, Target, glass};
use crate::canvas::{Hit, Live};
use crate::cli::Mode;
use crate::clips::Clips;
use crate::color::{Color, Palette};
use crate::day::Day;
use crate::desk::Desk;
use crate::field::Field;
use crate::frame::{Content, Frame, ImageId, Measure, Node, NodeId, Picture};
use crate::glyph::Glyph;
use crate::keyboard::{Key, Taken};
use crate::layout::{DipRect, PixelRect, to_dip, to_pixels};
use crate::note::Note;
use crate::options::Options;
use crate::panel::{
    Action, Anchor, Around, Button, Menu, Prompt, Question, RecentFile, Row, app_menu, bar_menu,
    folder_menu, window_menu,
};
use crate::pill::{Face, MediaRequest, Pill, Song, SoundRequest, Volume};
use crate::quick::{Fact, Pictures, Quick, SystemRequest};
use crate::screen::Front;
use crate::search::{Entry, Session, Usage};
use crate::settings::{Hiding, Settings};
use crate::start::{Start, Step};
use crate::style::Style;
use crate::switch::TRIAL_SECONDS;
use crate::taskbar::RehideLimiter;
use crate::tiles::Switcher;
use crate::titles::{self, Titles};
use crate::update::{Found, Source, Updates, WEBSITE};
use crate::weather;

mod hover;
mod panels;
use hover::Rest;
use panels::{Kind, Panel};

/// What Windows looks like right now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dark: bool,
    pub animations: bool,
    pub transparency: bool,
    /// From the wallpaper.
    pub accent: Color,
}

/// A monitor, and the line that the bar floats above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub whole: PixelRect,
    pub dpi: u32,
    pub primary: bool,
    /// Both in pixels, in the coordinates of the whole desktop.
    pub top: i32,
    pub bottom: i32,
    /// The places above the strip and under the bar are reserved for them.
    pub owned: bool,
    /// Maximized windows leave the place of the strip free.
    pub room: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The pointer moved over the bar. Places are in dips from the corner of
    /// the monitor with this number.
    Moved {
        screen: usize,
        x: f32,
        y: f32,
    },
    /// It left the bar.
    Gone,
    /// Another window took the mouse while a button was down, so nobody will hear
    /// when it is let go.
    MouseTaken,
    Pressed {
        screen: usize,
        x: f32,
        y: f32,
        button: MouseButton,
    },
    Released {
        screen: usize,
        x: f32,
        y: f32,
        button: MouseButton,
    },
    /// A click somewhere else. Only sent while `Command::WatchClicks(true)` is
    /// in force.
    PressedElsewhere,
    /// One second passed. Only sent while `Command::Tick(true)` is in force.
    Second,
    /// Time for the next hop. Only sent while `Command::Beat(true)` is in force.
    Beat,
    Clock(ClockText),
    /// Monitors, scaling or the free area changed.
    DisplayChanged,
    Screens(Vec<Screen>),
    /// Theme, wallpaper or effects may have changed.
    LookChanged,
    Look(Look),
    /// All windows that belong on a taskbar. The one used last comes first.
    Windows(Vec<WindowInfo>),
    Front(Front),
    Loaded {
        app: u64,
        picture: Option<Picture>,
        name: Option<String>,
    },
    Recent {
        app: u64,
        files: Vec<RecentFile>,
    },
    NotStarted(u64),
    /// Another program started, changed or ended its music.
    Song(Option<Song>),
    /// The picture that belongs to the song.
    Cover(Option<Picture>),
    /// `flash` is off when nobody changed it, like right after the start.
    Volume {
        volume: Volume,
        flash: bool,
    },
    /// The Windows key was tapped.
    StartKey,
    /// Letters, while a panel has the keyboard.
    Typed(String),
    Key(Key),
    /// Our window has the focus. Answers `Command::Keys(true)`.
    KeysReady,
    /// Another window has the focus now, or ours didn't get it.
    KeysLost,
    /// Alt+Tab was pressed. `back` with Shift.
    ListOpened {
        back: bool,
    },
    ListKey(Key),
    ListTyped(String),
    /// Alt was released.
    ListChosen,
    /// Win+Tab was pressed.
    Overview,
    /// The time from `Command::Wait` is over.
    Waited,
    /// The answer to `SoundRequest::Turn`. `None` if the app has no sound.
    AppVolume {
        app: u64,
        volume: Option<Volume>,
    },
    /// Somebody carries something over the bar with the mouse, from another
    /// program.
    Carried {
        screen: usize,
        x: f32,
        y: f32,
    },
    /// It was carried away again.
    CarriedAway,
    /// Files were let go here.
    Dropped {
        screen: usize,
        x: f32,
        y: f32,
        files: Vec<String>,
    },
    /// The system told us something about itself.
    Fact(Fact),
    /// The settings file was read again.
    Settings(Box<Settings>),
    /// Text was copied somewhere.
    Clip(String),
    /// Win+V.
    ClipsKey,
    /// Win and a number. `new` with Shift.
    Number {
        place: usize,
        new: bool,
    },
    /// Positive away from the user.
    Wheel {
        screen: usize,
        x: f32,
        y: f32,
        turns: f32,
    },
    /// Every app that Windows knows.
    Apps(Vec<Entry>),
    /// Files whose name fits the text.
    Found {
        text: String,
        files: Vec<Entry>,
    },
    Pictured {
        open: String,
        big: bool,
        picture: Option<Picture>,
    },
    QuitRequested,
    /// Explorer started again, or the main screen's scaling changed.
    TaskbarCreated,
    /// Explorer showed a taskbar window.
    TaskbarShown,
    GuardDied,
    /// The answer to `Command::LookForUpdate`, or that an update couldn't start.
    Update(Found),
}

/// Work for the threads that may wait for other programs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Start {
        app: Option<u64>,
        target: Launch,
    },
    /// Open a text file in Notepad.
    Edit(String),
    Focus(isize),
    /// Bring it above the others, while the mouse belongs to another program.
    Raise(isize),
    Minimize(isize),
    Maximize(isize),
    Restore(isize),
    Close(Vec<isize>),
    /// Ends the processes of these windows.
    End(Vec<isize>),
    /// Find the icon and the proper name of an app.
    Load {
        app: u64,
        target: Option<String>,
        /// The picture that the app or the user has chosen for it.
        icon: Option<String>,
        app_id: Option<String>,
        window: isize,
        size: u32,
    },
    Recent {
        app: u64,
        app_id: String,
    },
    /// All apps, for Start.
    Apps,
    /// Files and folders with this in their name.
    Find(String),
    /// The picture of an app or a file in Start.
    Picture {
        open: String,
        big: bool,
        /// In pixels.
        size: u32,
    },
    /// Open the folder of a file and select it there.
    Show(String),
    /// Start it as administrator. Windows asks the user.
    Elevate(Launch),
    /// The window of Windows with everything about a file.
    Properties(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Redraw,
    ReadScreens,
    ReadLook,
    /// Read the open windows again, because their titles are about to be shown.
    ReadWindows,
    Tick(bool),
    Beat(bool),
    /// Let an app's icon jump once.
    Hop(NodeId),
    WatchClicks(bool),
    /// Send `Event::Waited` once after this many milliseconds, or don't.
    Wait(Option<u32>),
    Ask(Request),
    /// A picture for `ui`, and the one it replaces.
    Image {
        id: ImageId,
        picture: Picture,
        replaces: Option<ImageId>,
    },
    /// A picture that nothing shows any more.
    Forget(ImageId),
    SavePins(Vec<Pin>),
    Media(MediaRequest),
    Sound(SoundRequest),
    System(SystemRequest),
    /// The answer is `Event::Settings`.
    ReadSettings,
    SaveSettings(String),
    /// Other keys belong to Cuttlebar now.
    TakeKeys(Taken),
    /// Send `Event::Clip` for everything that is copied, or stop.
    WatchClips(bool),
    /// The widgets go right above this window, or below all windows.
    LayDesk(Option<isize>),
    /// The timer has ended.
    Chime,
    /// Take the keyboard focus, or give it back.
    Keys(bool),
    /// This window gets the focus instead of the one that had it before.
    HandOver(isize),
    /// The keyboard hook can stop sending keys to the list of windows.
    ListClosed,
    /// The keyboard hook can stop catching letters for Start.
    HookReady,
    /// A good moment to install the hook again, if it is old.
    RenewHook,
    /// The hook can't hear the keys of the window in front, or can again.
    Above(bool),
    /// The screen stays on, or may turn off again.
    KeepAwake(bool),
    /// Put this text on the clipboard.
    Copy(String),
    /// The pointer is over text that can be edited, or not any more.
    Beam(bool),
    /// Files can be let go where the pointer is.
    Catches(bool),
    SaveUsage(String),
    SaveNote(String),
    /// Where each window goes when it is minimized.
    Places(Vec<(isize, PixelRect)>),
    Session(Session),
    OpenSettings,
    /// The text that is inside the program.
    OpenLicences,
    /// A game started or ended.
    Playing(bool),
    /// Ask whether there is a new version, and fetch it.
    LookForUpdate,
    /// Install it now.
    Update,
    HideTaskbarAgain,
    RestartGuard,
    /// Stop the guard's countdown and start this app at every login.
    Keep,
    /// The guard does this, because it involves ending this process.
    Undo,
    /// Restore the taskbar, then exit.
    Exit,
    /// Something keeps showing the taskbar: restore it, exit and tell the user.
    GiveUp,
}

/// Everything that is known when the app starts.
pub struct Setup {
    pub mode: Mode,
    pub trial: bool,
    pub can_undo: bool,
    pub settings: Settings,
    pub pins: Vec<Pin>,
    pub usage: Usage,
    /// The text of the quick note.
    pub note: String,
    pub look: Look,
    pub clock: ClockText,
    /// What is known before the first picture.
    pub battery: Fact,
    pub screens: Vec<Screen>,
    /// Where new versions come from.
    pub updates: Source,
    pub measure: Rc<dyn Measure>,
}

/// What one monitor shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub frame: Frame,
    /// The parts that take clicks. Everything else reaches the windows below.
    pub input: Vec<DipRect>,
    /// Live pictures of other windows, above the frame.
    pub live: Vec<Live>,
}

struct OpenMenu {
    screen: usize,
    menu: Menu,
    /// What was clicked.
    target: Target,
    /// The app that it is about.
    app: Option<u64>,
    /// Something in Start. Then the menu lies above that panel.
    entry: Option<Entry>,
    middle: f32,
    anchor: Anchor,
    recent: Vec<RecentFile>,
    over: Option<usize>,
    /// "End app" was clicked once.
    sure: bool,
}

struct Starting {
    app: u64,
    windows: usize,
    hops: u32,
}

/// Milliseconds between two clicks that belong together.
const DOUBLE_CLICK: u64 = 500;

/// An app that opens a window again within this time, in milliseconds, wasn't
/// used twice.
const COUNTS_ONCE: u64 = 60_000;

/// How often an icon hops while its app takes long to open a window.
const MOST_HOPS: u32 = 12;

/// An icon that the pointer pulls along the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    screen: usize,
    app: u64,
    /// From the pointer to the middle of the icon.
    grip: f32,
    /// The middle of the icon.
    x: f32,
    /// The order of the pins has changed.
    changed: bool,
}

/// An icon that is pulled less far than this was only clicked.
const DRAG_AFTER: f32 = 7.0;

pub struct State {
    mode: Mode,
    can_undo: bool,
    limiter: RehideLimiter,
    settings: Settings,
    style: Style,
    look: Look,
    palette: Palette,
    pins: Vec<Pin>,
    windows: Vec<WindowInfo>,
    apps: Apps,
    clock: ClockText,
    screens: Vec<(Screen, Bar)>,
    front: Front,
    /// The program of the running full-screen game.
    game: Option<String>,
    pointer: Option<(usize, Pointer)>,
    /// Where it was last, on its monitor.
    pointer_at: (f32, f32),
    pressed: Option<(usize, Target, MouseButton)>,
    /// Where that was.
    pressed_at: f32,
    drag: Option<Drag>,
    /// Something from another program is over the bar.
    carried: bool,
    /// What the shell was told about that.
    catches: bool,
    /// The app whose volume was changed with the wheel. Until the pointer goes
    /// somewhere else, it is shown there.
    loud: Option<(u64, Option<Volume>)>,
    /// The new name of the folder whose panel is open.
    naming: Option<Field>,
    /// Notifications that don't count as unread any more.
    read: Vec<u32>,
    /// The first list has come. What was in it is old.
    knows_news: bool,
    /// How often the button went down at one place, and when and where that was.
    clicks: (u32, u64, (f32, f32)),
    menu: Option<OpenMenu>,
    pill: Pill,
    face: Face,
    start: Start,
    quick: Quick,
    day: Day,
    desk: Desk,
    options: Options,
    clips: Clips,
    note: Note,
    /// What the shell was told about minimized windows.
    places: Vec<(isize, PixelRect)>,
    /// The monitors where the bar has gone below the edge.
    away: Vec<usize>,
    /// Minutes since the weather was asked for.
    weather_age: u32,
    updates: Updates,
    /// Small pictures of programs, for the panels.
    pictures: Pictures,
    panel: Option<Panel>,
    switcher: Switcher,
    rest: Rest,
    /// This app was clicked, so its preview stays away until the pointer leaves.
    clicked: Option<u64>,
    /// The text that files are being looked for with.
    sought: Option<String>,
    /// The first picture is out. Until then only the bar gets drawn, because it
    /// should be there quickly.
    began: bool,
    /// The time of the last event.
    now: u64,
    /// What the shell was told last.
    ticking: bool,
    watching: bool,
    has_keys: bool,
    beam: bool,
    /// And the button under the pointer.
    prompt: Option<(Question, Option<Button>)>,
    starting: Vec<Starting>,
    /// When an app was counted last, by what opens it.
    counted: HashMap<String, u64>,
    /// The apps that were open at the start have been looked at.
    counts: bool,
    images: u64,
    measure: Rc<dyn Measure>,
}

impl State {
    pub fn new(setup: Setup) -> (Self, Vec<Command>) {
        let mut state = Self {
            mode: setup.mode,
            can_undo: setup.can_undo,
            limiter: RehideLimiter::default(),
            style: style(&setup.settings),
            palette: palette(&setup.settings, setup.look),
            settings: setup.settings,
            look: setup.look,
            pins: setup.pins,
            windows: Vec::new(),
            apps: Apps::default(),
            clock: setup.clock,
            screens: Vec::new(),
            front: Front::default(),
            game: None,
            pointer: None,
            pointer_at: (0.0, 0.0),
            pressed: None,
            pressed_at: 0.0,
            drag: None,
            carried: false,
            catches: false,
            loud: None,
            naming: None,
            read: Vec::new(),
            knows_news: false,
            clicks: (0, 0, (0.0, 0.0)),
            menu: None,
            pill: Pill::default(),
            face: Face::Idle,
            start: Start::new(setup.usage),
            quick: Quick::default(),
            day: Day::default(),
            desk: Desk::default(),
            options: Options::default(),
            clips: Clips::default(),
            note: Note::new(setup.note, &*setup.measure),
            places: Vec::new(),
            away: Vec::new(),
            weather_age: 0,
            updates: Updates::new(setup.updates),
            pictures: Pictures::new(),
            panel: None,
            switcher: Switcher::default(),
            rest: Rest::default(),
            clicked: None,
            sought: None,
            began: false,
            now: 0,
            ticking: false,
            watching: false,
            has_keys: false,
            beam: false,
            prompt: setup.trial.then_some((Question::Keep(TRIAL_SECONDS), None)),
            starting: Vec::new(),
            counted: HashMap::new(),
            counts: false,
            images: 0,
            measure: setup.measure,
        };
        state.quick.learn(setup.battery);
        let services = state.services(None);
        state.palette = palette(&state.settings, state.shown_look());
        state.apps.update(&state.pins, vec![]);
        state.set_screens(setup.screens);
        let mut commands = state.load_icons(false);
        commands.push(Command::Ask(Request::Apps));
        commands.extend(services);
        if setup.updates == Source::Folder {
            commands.push(Command::LookForUpdate);
        }
        commands.extend(state.keep_up());
        commands.push(Command::Redraw);
        (state, commands)
    }

    /// Has the window in front more rights than Cuttlebar?
    pub fn is_front_above(&self) -> bool {
        self.front.above
    }

    pub fn animations(&self) -> bool {
        self.shown_look().animations
    }

    /// How it looks now. Less glass and no movement while Windows saves energy.
    fn shown_look(&self) -> Look {
        let saves = self.settings.saver && self.quick.battery.is_some_and(|b| b.saver);
        // Until the sun is known, Windows decides.
        let night = Some(&self.settings).filter(|s| s.day_night);
        let night = night.and_then(|s| self.desk.daylight(s)).map(|day| !day);
        Look {
            dark: night.unwrap_or(self.look.dark),
            animations: self.look.animations && !saves,
            transparency: self.look.transparency && !saves,
            ..self.look
        }
    }

    /// Starts and stops what the settings ask for. `old` is `None` at the start.
    fn services(&mut self, old: Option<&Settings>) -> Vec<Command> {
        let new = self.settings.clone();
        let mut commands = Vec::new();
        let changed =
            |of: fn(&Settings) -> bool| Some(of(&new)).filter(|on| *on != old.is_some_and(of));
        match changed(|s| s.notifications) {
            Some(true) => commands.push(Command::System(SystemRequest::News)),
            Some(false) => self.day.set_news(None, false),
            None => {}
        }
        if let Some(on) = changed(|s| s.clipboard) {
            commands.push(Command::WatchClips(on));
            if !on {
                self.clips.forget_all();
            }
        }
        self.quick.clips = new.clipboard;
        self.quick.theme = new.theme;
        self.start.engine = new.web;
        self.start.most_used = new.most_used;
        self.pill.shows_load = new.load;
        let wish = new.weather_wish();
        if wish != old.and_then(Settings::weather_wish) {
            self.day.weather = wish.is_some().then(|| Err("Asking for the weather".into()));
            commands.extend(self.ask_for_weather());
        } else if new.weather && wish.is_none() {
            let text = "Set a place for the weather in the settings";
            self.day.weather = Some(Err(text.into()));
        } else if !new.weather {
            self.day.weather = None;
        }
        if Desk::wants(&new) != old.and_then(Desk::wants) {
            commands.extend(self.ask_for_zones());
        }
        if old.is_some_and(|old| old.taken_keys() != new.taken_keys()) {
            commands.push(Command::TakeKeys(new.taken_keys()));
        }
        commands
    }

    fn ask_for_zones(&self) -> Option<Command> {
        // Nobody sees the desktop during a game.
        let zones = Desk::wants(&self.settings).filter(|_| self.game.is_none())?;
        Some(Command::System(SystemRequest::Zones(zones)))
    }

    fn ask_for_weather(&mut self) -> Vec<Command> {
        self.weather_age = 0;
        let wish = self.settings.weather_wish();
        wish.map(|w| Command::System(SystemRequest::Weather(w))).into_iter().collect()
    }

    /// Once a minute. A game has the PC for itself.
    fn look_after_updates(&mut self) -> Option<Command> {
        let may = self.settings.updates && self.game.is_none();
        (may && self.updates.minute()).then_some(Command::LookForUpdate)
    }

    /// Shows the notice about a new version as soon as it disturbs nobody.
    fn ask_about_update(&mut self) -> Vec<Command> {
        let covered = (0..self.screens.len()).any(|screen| self.is_covered(screen));
        if self.prompt.is_some() || covered || !self.settings.updates {
            return vec![];
        }
        let Some(version) = self.updates.question() else { return vec![] };
        self.prompt = Some((Question::Update { version, loses: false }, None));
        vec![Command::Redraw]
    }

    /// The first minute after a switch, with a question that can't wait.
    fn is_on_trial(&self) -> bool {
        matches!(self.prompt, Some((Question::Keep(_), _)))
    }

    /// Everything that depends on the settings changes at once.
    fn apply(&mut self, settings: Settings) -> Vec<Command> {
        if settings == self.settings {
            return vec![];
        }
        let (pixels, reserved) = (self.icon_pixels(), (self.reserved(), self.reserved_above()));
        let old = std::mem::replace(&mut self.settings, settings);
        self.style = style(&self.settings);
        self.palette = palette(&self.settings, self.shown_look());
        let mut commands = self.services(Some(&old));
        if self.icon_pixels() > pixels {
            commands.extend(self.load_icons(true));
        }
        if (self.reserved(), self.reserved_above()) != reserved {
            commands.push(Command::ReadScreens);
        }
        if !self.settings.updates {
            self.updates.forget();
            self.prompt = self.prompt.filter(|_| self.is_on_trial());
        }
        commands.extend(self.redraw());
        commands
    }

    fn change(&mut self, key: &str, value: toml::Value) -> Vec<Command> {
        let mut settings = self.settings.clone();
        if !settings.set(key, value) {
            return vec![];
        }
        let mut commands = self.apply(settings);
        if !commands.is_empty() {
            commands.push(Command::SaveSettings(self.settings.to_text()));
        }
        commands
    }

    /// Height in dips of the strip that maximized windows should leave free.
    pub fn reserved(&self) -> f32 {
        match self.settings.auto_hide {
            Hiding::Never => self.style.reserved(),
            // Full windows get the whole screen, or hiding would be no use.
            Hiding::Full | Hiding::Always => 0.0,
        }
    }

    /// The same at the upper edge.
    pub fn reserved_above(&self) -> f32 {
        if self.settings.top_strip { STRIP } else { 0.0 }
    }

    /// Where something on the bar is at rest.
    pub fn place_of(&self, screen: usize, target: Target) -> Option<DipRect> {
        self.screens.get(screen)?.1.rect_of(target)
    }

    /// Where a button of the open panel is, for the pictures of `--render`.
    pub fn place_in_panel(&self, hit: &crate::canvas::Hit) -> Option<DipRect> {
        self.panel_on(self.panel.as_ref()?.screen)?.place_of(hit)
    }

    /// `None` while the monitor belongs to something in full screen.
    pub fn view(&self, screen: usize) -> Option<View> {
        let (place, bar) = self.screens.get(screen)?;
        if self.is_covered(screen) {
            // Alt+Tab has to work above a video too.
            let list =
                self.panel_on(screen).filter(|_| self.open_kind() == Some(Kind::Switcher))?;
            let (nodes, live) = (list.nodes, list.live);
            return Some(View { frame: Frame { nodes }, input: vec![list.rect], live });
        }
        let mut nodes = Vec::new();
        let mut live = Vec::new();
        let mut input: Vec<_> = bar.input().collect();
        let pointer = match (self.pointer, &self.menu) {
            (Some((on, pointer)), None) if on == screen => pointer,
            _ => Pointer::default(),
        };
        let below = titles_input(self.titles_on(screen), |titles| {
            let over = match pointer.over {
                Some(Target::Title(button)) => Some(button),
                _ => None,
            };
            let window = self.front.window;
            titles.nodes(window, &self.palette, self.front.maximized, over, pointer.pressed)
        });
        nodes.extend(below.0);
        let bar_begins = nodes.len();
        let content = self.content(bar.strip.is_some());
        bar.nodes(&content, &self.palette, pointer, &*self.measure, &mut nodes);
        if self.away.contains(&screen) {
            // It slides below the edge. Only a thin line there still listens.
            let area = area(place);
            let way = area.bottom - bar.top() + 8.0;
            for node in &mut nodes[bar_begins..] {
                node.rect.y += way;
                node.opacity = 0.0;
            }
            input = vec![DipRect::new(area.left, area.bottom - 2.0, area.right - area.left, 2.0)];
        }
        if let Some(strip) = &bar.strip {
            strip.nodes(&content, &self.palette, pointer, &*self.measure, &mut nodes);
            input.extend(strip.input());
        }
        input.extend(below.1);
        if self.settings.quick_note {
            let open = pointer.over == Some(Target::Corner)
                || self.panel.as_ref().is_some_and(|p| p.screen == screen && p.kind == Kind::Note);
            let area = area(place);
            if open {
                let tile = corner_tile(&area);
                let back = Content::Glass(glass(&self.palette, 0.85, 13.0));
                nodes.push(Node::new(NodeId::of("corner"), tile, back));
                let sign = Content::Glyph { glyph: Glyph::Note, color: self.palette.text };
                nodes.push(Node::new(NodeId::of("corner sign"), tile.centered(20.0, 20.0), sign));
            }
            input.push(corner(&area, open));
        }
        if let Some(panel) = self.panel_on(screen) {
            input.push(panel.rect);
            nodes.extend(panel.nodes);
            live = panel.live;
        }
        if let Some(open) = self.menu.as_ref().filter(|m| m.screen == screen) {
            open.menu.nodes(&self.palette, open.over, &mut nodes);
            input.push(open.menu.rect);
        }
        if let (Some(prompt), Some((_, over))) = (self.prompt_on(screen), self.prompt) {
            prompt.nodes(&self.palette, over, &mut nodes);
            input.push(prompt.rect);
        }
        if self.settings.side_strip {
            input.push(edge(&area(place)));
        }
        debug_assert!(
            {
                let mut ids = std::collections::HashSet::new();
                nodes.iter().all(|n| ids.insert(n.id))
            },
            "two parts have the same id"
        );
        Some(View { frame: Frame { nodes }, input, live })
    }

    /// The round buttons, if the window in front is on this monitor.
    fn titles_on(&self, screen: usize) -> Option<Titles> {
        let front = &self.front;
        if !self.settings.title_buttons || front.moving || front.buttons.width <= 0 {
            return None;
        }
        let (app, window) = self.front_window()?;
        let name = window.exe.rsplit(['\\', '/']).next().unwrap_or_default();
        let known = |n: &String| n.trim().eq_ignore_ascii_case(name) || n.trim() == app.name;
        if self.settings.is_game(&window.exe) || self.settings.title_skip.iter().any(known) {
            return None;
        }
        let (place, _) = self.screens.get(screen)?;
        let (r, whole) = (front.buttons, place.whole);
        let (x, y) = (r.x + r.width / 2, r.y + r.height / 2);
        let inside = (whole.x..whole.x + whole.width).contains(&x)
            && (whole.y..whole.y + whole.height).contains(&y);
        let dips = |pixels| to_dip(pixels, place.dpi);
        let rect =
            DipRect::new(dips(r.x - whole.x), dips(r.y - whole.y), dips(r.width), dips(r.height));
        // Something far too large or too small isn't a row of buttons.
        let fits = (30.0..260.0).contains(&rect.width) && (16.0..70.0).contains(&rect.height);
        (inside && fits).then(|| Titles::new(rect, front.can))
    }

    /// Where the windows go when they are minimized: into their app's icon.
    fn icon_places(&self) -> Vec<(isize, PixelRect)> {
        let screen = self.screens.iter().find(|(s, _)| s.primary);
        let Some((place, bar)) = screen.filter(|_| self.settings.to_icon) else { return vec![] };
        let mut places = Vec::new();
        for app in &self.apps.list {
            // What is in a folder goes there.
            let place_of = Target::App(self.apps.place_of(app.id));
            let Some(r) = bar.rect_of(place_of) else { continue };
            let pixels = |dips| to_pixels(dips, place.dpi);
            let rect = PixelRect {
                x: place.whole.x + pixels(r.x),
                y: place.whole.y + pixels(r.y),
                width: pixels(r.width),
                height: pixels(r.height),
            };
            places.extend(app.windows.iter().map(|w| (w.handle, rect)));
        }
        places
    }

    /// The widgets on the desktop, and the monitor that they are on.
    pub fn desk(&self) -> Option<(usize, Frame)> {
        if !self.settings.widgets || self.game.is_some() || !self.began {
            return None;
        }
        let screen = self.screens.iter().position(|(s, _)| s.primary)?;
        let (place, bar) = &self.screens[screen];
        let free = area(place);
        let above = if bar.strip.is_some() { STRIP } else { 0.0 };
        // The bar may come back, so its place stays free.
        let area = Area { top: free.top + above, bottom: bar.top(), ..free };
        let (weather, palette) = (self.day.weather.as_ref(), &self.palette);
        let nodes =
            self.desk.nodes(&self.settings, &self.clock, weather, area, palette, &*self.measure);
        Some((screen, Frame { nodes }))
    }

    /// The monitor belongs to something in full screen.
    fn is_covered(&self, screen: usize) -> bool {
        let covers = |(s, _): &(Screen, Bar)| self.front.covers(s.whole);
        self.game.is_some() || self.screens.get(screen).is_some_and(covers)
    }

    /// Without room of its own, the strip would lie on the close button of a
    /// maximized window. So it goes away while the window in front reaches under
    /// it, and the clock moves down to the bar.
    fn has_strip(&self, place: &Screen) -> bool {
        // A maximized window on the next monitor sticks out to this one by the
        // width of its invisible border. That doesn't count.
        let (border, middle) = (to_pixels(24.0, place.dpi), to_pixels(STRIP / 2.0, place.dpi));
        let line = PixelRect {
            x: place.whole.x + border,
            y: place.top + middle,
            width: place.whole.width - 2 * border,
            height: 1,
        };
        self.settings.top_strip && (place.room || !self.front.reaches(line))
    }

    fn content(&self, top: bool) -> BarContent<'_> {
        let front = self.front_window();
        BarContent {
            top,
            front: front.map(|(app, window)| (app.name.as_str(), window.title.as_str())),
            apps: self.apps.on_bar(),
            active: self.front.window,
            clock: &self.clock,
            start: self.settings.start_button,
            pill: Some(&self.face),
            volume: self.pill.flashing(),
            status: self.settings.status.then(|| Status {
                connection: &self.quick.connection,
                battery: self.quick.battery,
                news: self.day.has_new() && !self.quick.quiet,
            }),
            label: self.label(),
            dragged: self.drag.map(|drag| (drag.app, drag.x)),
        }
    }

    fn label(&self) -> Label {
        let over = self.pointer.and_then(|(_, pointer)| pointer.over);
        match (self.open_kind(), self.loud) {
            _ if self.drag.is_some() => Label::Nothing,
            (_, Some((app, volume))) if over == Some(Target::App(app)) => Label::Volume(volume),
            (Some(Kind::Preview(_)), _) => Label::Nothing,
            // The panel of the folder has its name.
            (Some(Kind::Folder(app) | Kind::Rename(app)), _) if over == Some(Target::App(app)) => {
                Label::Nothing
            }
            _ if self.carried => Label::OpenWith,
            _ => Label::Name,
        }
    }

    /// Counts the messages of each app: what its windows say in their titles, or
    /// how many notifications came since it was in front, if that is more.
    fn count_unread(&mut self) {
        let news = self.day.list();
        for app in &mut self.apps.list {
            let own = news.iter().filter(|n| app.is_told_by(n)).map(|n| n.id);
            if app.is_active(self.front.window) {
                self.read.extend(own.clone());
            }
            let new = own.filter(|id| !self.read.contains(id)).count() as u32;
            let counts = self.settings.badges && !app.is_folder();
            app.unread = if counts { app.unread_in_titles().max(new) } else { 0 };
        }
        self.read.retain(|id| news.iter().any(|n| n.id == *id));
        self.read.sort_unstable();
        self.read.dedup();
        self.apps.look_into_folders(self.front.window);
    }

    /// `None` on the desktop, and for windows that don't belong on a taskbar.
    fn front_window(&self) -> Option<(&App, &WindowInfo)> {
        let windows = self.apps.list.iter().flat_map(|a| a.windows.iter().map(move |w| (a, w)));
        let mut windows = windows.filter(|(_, w)| w.handle == self.front.window && !w.minimized);
        windows.next()
    }

    /// Where the text in Start is, in pixels of the whole desktop.
    pub fn typing_place(&self) -> (i32, i32) {
        let place = self.panel.as_ref().and_then(|p| {
            let (screen, _) = self.screens.get(p.screen)?;
            let rect = self.panel_on(p.screen)?.rect;
            let pixels = |dips| to_pixels(dips, screen.dpi);
            Some((screen.whole.x + pixels(rect.x + 64.0), screen.whole.y + pixels(rect.y + 58.0)))
        });
        place.unwrap_or_default()
    }

    /// The question is only asked on the main monitor.
    fn prompt_on(&self, screen: usize) -> Option<Prompt> {
        let (place, bar) = self.screens.get(screen).filter(|(s, _)| s.primary)?;
        let (mut question, _) = self.prompt?;
        // A notice doesn't lie over something that the user has opened.
        if !self.is_on_trial() && (self.panel.is_some() || self.menu.is_some()) {
            return None;
        }
        if let Question::Update { loses, .. } = &mut question {
            let copied = self.clips.get(0).is_some();
            *loses = copied || self.pill.has_timer() || self.quick.is_awake();
        }
        Some(Prompt::place(question, area(place), bar.top() - 14.0))
    }

    fn set_screens(&mut self, screens: Vec<Screen>) {
        self.count_unread();
        self.face = self.pill.face(self.now);
        let layout = |s: Screen| {
            let content = self.content(self.has_strip(&s));
            (s, Bar::layout(&content, self.style, area(&s), &*self.measure))
        };
        let screens = screens.into_iter().map(layout).collect();
        self.screens = screens;
    }

    /// Places everything again after a change in what the bar shows.
    fn arrange(&mut self) {
        let screens = self.screens.iter().map(|(s, _)| *s).collect();
        self.set_screens(screens);
    }

    fn redraw(&mut self) -> Vec<Command> {
        self.arrange();
        vec![Command::Redraw]
    }

    /// `now_ms` counts from any fixed moment.
    pub fn handle(&mut self, event: Event, now_ms: u64) -> Vec<Command> {
        (self.began, self.now) = (true, now_ms);
        let mut commands = self.react(event);
        commands.extend(self.keep_up());
        commands
    }

    /// Asks for the seconds and for clicks elsewhere only while something needs
    /// them, so that the process can sleep.
    fn keep_up(&mut self) -> Vec<Command> {
        // First, because it can open or close a panel.
        let mut commands = self.ask_about_update();
        commands.extend(self.come_back());
        commands.extend(self.watch_rest());
        commands.extend(self.look_after_text());
        let opens = |a: &App| self.carried && a.can_open_files() && self.is_over(a.id);
        let catches = self.apps.list.iter().any(opens);
        if replace(&mut self.catches, catches) {
            commands.push(Command::Catches(catches));
        }
        let pill = self.open_kind() == Some(Kind::Pill);
        let ticks = self.is_on_trial() || self.pill.ticks(pill) || self.shows_load();
        let ticks = ticks || self.note.is_unsaved();
        if replace(&mut self.ticking, ticks) {
            commands.push(Command::Tick(ticks));
        }
        let watch = self.menu.is_some() || self.panel.is_some();
        if replace(&mut self.watching, watch) {
            commands.push(Command::WatchClicks(watch));
        }
        commands.extend(self.panel_needs());
        let places = self.icon_places();
        if places != self.places {
            self.places.clone_from(&places);
            commands.push(Command::Places(places));
        }
        commands
    }

    fn save_note(&mut self) -> Option<Command> {
        self.note.unsaved().map(Command::SaveNote)
    }

    /// The numbers about the PC are on a screen right now.
    fn shows_load(&self) -> bool {
        let open = self.open_kind() == Some(Kind::Pill);
        let shown = |s: usize| !self.away.contains(&s) && !self.is_covered(s);
        let visible = (0..self.screens.len()).any(shown);
        self.pill.needs_load(open) && (open || visible)
    }

    fn react(&mut self, event: Event) -> Vec<Command> {
        match event {
            Event::Moved { screen, x, y } => self.moved(screen, x, y),
            Event::Gone => {
                self.pressed = None;
                (self.loud, self.clicked) = (None, None);
                let mut commands = self.let_go();
                let over_menu = self.menu.as_mut().and_then(|m| m.over.take()).is_some();
                let over_button = self.prompt.as_mut().and_then(|(_, over)| over.take()).is_some();
                let over_panel = self.panel.as_mut().and_then(|p| p.touch.over.take()).is_some();
                let over_bar = self.pointer.take().is_some();
                commands.extend(redraw_if(over_menu || over_button || over_panel || over_bar));
                commands
            }
            Event::Carried { screen, x, y } => {
                let begins = replace(&mut self.carried, true);
                if begins {
                    // An earlier click on the icon has nothing to do with this.
                    self.clicked = None;
                }
                let mut commands = redraw_if(begins);
                commands.extend(self.moved(screen, x, y));
                commands
            }
            Event::CarriedAway => self.put_down(),
            Event::Dropped { screen, x, y, files } => {
                let mut commands = self.moved(screen, x, y);
                let in_folder = self.panel.as_ref().and_then(|p| p.touch.over.clone());
                let app = match (self.target_at(screen, x, y), in_folder) {
                    (_, Some(Hit::App(app))) | (Some(Target::App(app)), _) => Some(app),
                    _ => None,
                };
                let launch = app.and_then(|app| self.apps.get(app)?.open_with(&files));
                if let (Some(app), Some(launch)) = (app, launch) {
                    commands.extend(self.start_with(app, launch));
                }
                commands.extend(self.put_down());
                commands
            }
            Event::AppVolume { app, volume } => {
                // The pointer may be somewhere else by now.
                if !self.is_over(app) {
                    return vec![];
                }
                self.loud = Some((app, volume));
                vec![Command::Redraw]
            }
            Event::MouseTaken => {
                self.pressed = None;
                self.let_go()
            }
            Event::Pressed { screen, x, y, button } => self.press(screen, x, y, button),
            Event::Released { screen, x, y, button } => self.release(screen, x, y, button),
            Event::PressedElsewhere => self.close_all(),
            Event::Second => self.second(),
            Event::Beat => self.beat(),
            Event::Clock(clock) if clock == self.clock => vec![],
            Event::Clock(clock) => {
                self.clock = clock;
                let mut commands = self.redraw();
                if self.settings.notifications {
                    // Not every PC tells about new ones, so look once a minute.
                    commands.push(Command::System(SystemRequest::News));
                }
                commands.extend(self.ask_for_zones());
                self.weather_age += 1;
                if self.weather_age >= weather::PAUSE {
                    commands.extend(self.ask_for_weather());
                }
                commands.extend(self.look_after_updates());
                commands
            }
            Event::DisplayChanged => vec![Command::ReadScreens],
            Event::Screens(screens) => {
                if self.screens.iter().map(|(s, _)| s).eq(&screens) {
                    return vec![];
                }
                let before = self.icon_pixels();
                self.set_screens(screens);
                self.pointer = None;
                self.pressed = None;
                self.away.clear();
                let mut commands = self.close_all();
                if self.icon_pixels() > before {
                    commands.extend(self.load_icons(true));
                }
                commands.push(Command::Redraw);
                commands
            }
            Event::LookChanged => vec![Command::ReadLook],
            Event::Look(look) if look == self.look => vec![],
            Event::Look(look) => {
                self.look = look;
                self.palette = palette(&self.settings, self.shown_look());
                vec![Command::Redraw]
            }
            Event::Windows(windows) => self.set_windows(windows, false),
            Event::Front(front) if front == self.front => vec![],
            Event::Front(front) => {
                let moved_on = front.window != self.front.window;
                let changed = front.above != self.front.above;
                self.front = front;
                let mut commands = if moved_on { self.close_menu() } else { vec![] };
                commands.extend(self.look_for_games());
                commands.extend(self.redraw());
                if moved_on {
                    commands.push(Command::LayDesk(front.desktop.then_some(front.window)));
                    commands.push(Command::RenewHook);
                }
                if changed {
                    commands.push(Command::Above(front.above));
                }
                commands
            }
            Event::Loaded { app, picture, name } => self.loaded(app, picture, name),
            Event::Recent { app, files } => {
                match &mut self.menu {
                    Some(open) if open.app == Some(app) => open.recent = files,
                    _ => return vec![],
                }
                self.fill_menu();
                vec![Command::Redraw]
            }
            Event::NotStarted(app) => {
                self.starting.retain(|s| s.app != app);
                self.stop_beat()
            }
            Event::Song(song) => {
                let mut commands = Vec::new();
                if song.is_none() {
                    commands.extend(self.set_cover(None));
                }
                self.pill.set_song(song, self.now);
                commands.extend(self.redraw());
                commands
            }
            Event::Cover(picture) => {
                let mut commands = self.set_cover(picture);
                commands.extend(self.redraw());
                commands
            }
            Event::Volume { volume, flash } => {
                let shown = matches!(self.open_kind(), Some(Kind::Pill | Kind::Quick));
                self.pill.set_volume(volume, flash && !shown && !self.quick.quiet);
                self.redraw()
            }
            Event::StartKey => self.toggle_start(None),
            Event::Typed(text) => self.typed(&text),
            Event::Key(key) => self.key(key),
            Event::KeysReady => vec![Command::HookReady],
            // While Alt is down, the keys come from the hook.
            Event::KeysLost if self.open_kind() == Some(Kind::Switcher) && self.switcher.held => {
                vec![]
            }
            Event::KeysLost if self.open_kind().is_some_and(Kind::wants_keys) => self.close_panel(),
            Event::KeysLost => vec![],
            Event::Wheel { screen, x, y, turns } => self.wheel(screen, x, y, turns),
            Event::Apps(_) | Event::Found { .. } | Event::Pictured { .. } => {
                self.start_event(event)
            }
            Event::ListOpened { back } => self.open_list(back, true),
            Event::ListKey(key) => self.list_key(key),
            Event::ListTyped(text) => self.list_typed(&text),
            Event::ListChosen if self.switcher.held => self.list_key(Key::Enter),
            Event::ListChosen => vec![],
            Event::Overview if self.open_kind() == Some(Kind::Switcher) => self.close_panel(),
            Event::Overview => self.open_list(false, false),
            Event::Waited => self.rested(),
            Event::Fact(fact) => self.learn(fact),
            Event::Settings(settings) => self.apply(*settings),
            Event::Clip(text) => {
                if self.settings.clipboard {
                    self.clips.add(text);
                }
                redraw_if(self.open_kind() == Some(Kind::Clips))
            }
            Event::ClipsKey if self.open_kind() == Some(Kind::Clips) => self.close_panel(),
            Event::ClipsKey => self.open_on_main(Kind::Clips),
            Event::Number { place, new } => {
                let app = self.apps.on_bar().get(place).map(|a| a.id);
                let mut commands = self.close_all();
                commands.extend(match app {
                    Some(app) if new => self.start(app),
                    Some(app) => self.click(app, None),
                    None => vec![],
                });
                commands
            }
            Event::QuitRequested => self.save_note().into_iter().chain([Command::Exit]).collect(),
            Event::GuardDied => vec![Command::RestartGuard],
            Event::Update(found) => {
                self.updates.learn(found);
                if found != Found::Stuck {
                    return vec![];
                }
                self.prompt = Some((Question::Stuck, None));
                vec![Command::Redraw]
            }
            Event::TaskbarCreated | Event::TaskbarShown if self.mode == Mode::Full => {
                match (self.limiter.allow(self.now), event) {
                    (false, _) => vec![Command::GiveUp],
                    (true, Event::TaskbarCreated) => {
                        vec![Command::HideTaskbarAgain, Command::ReadScreens]
                    }
                    // The watch has already hidden it.
                    (true, _) => vec![],
                }
            }
            Event::TaskbarCreated => vec![Command::ReadScreens],
            Event::TaskbarShown => vec![],
        }
    }

    fn second(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        match &mut self.prompt {
            Some((Question::Keep(seconds), _)) if *seconds > 1 => *seconds -= 1,
            Some((Question::Keep(_), _)) => {
                self.prompt = None;
                commands.push(Command::Undo);
            }
            _ => {}
        }
        commands.extend(self.pill.second(self.now));
        commands.extend(self.save_note());
        if self.shows_load() {
            commands.push(Command::System(SystemRequest::Load));
        }
        commands.extend(self.redraw());
        commands
    }

    fn set_cover(&mut self, picture: Option<Picture>) -> Vec<Command> {
        let new = picture.as_ref().map(|_| self.new_image());
        let replaces = self.pill.set_cover(new);
        match (new, picture) {
            (Some(id), Some(picture)) => vec![Command::Image { id, picture, replaces }],
            _ => replaces.map(Command::Forget).into_iter().collect(),
        }
    }

    fn new_image(&mut self) -> ImageId {
        self.images += 1;
        ImageId(self.images)
    }

    fn moved(&mut self, screen: usize, x: f32, y: f32) -> Vec<Command> {
        self.pointer_at = (x, y);
        // Under a menu, the panel doesn't react.
        let (mut changed, mut commands) = match self.has_entry_menu() {
            true => (false, vec![]),
            false => self.moved_in_panel(screen, x, y),
        };
        if let Some(prompt) = self.prompt_on(screen)
            && let Some((_, over)) = &mut self.prompt
        {
            changed |= replace(over, prompt.button_at(x, y));
        }
        if let Some(open) = self.menu.as_mut().filter(|m| m.screen == screen) {
            changed |= replace(&mut open.over, open.menu.row_at(x, y));
        }
        changed |= self.pull(screen, x);
        // The icon is under the pointer the whole time, also between two places.
        let over = match self.drag {
            Some(drag) => Some(Target::App(drag.app)),
            None => self.target_at(screen, x, y),
        };
        self.clicked = self.clicked.filter(|app| over == Some(Target::App(*app)));
        let pressed = self.drag.is_none()
            && matches!(self.pressed, Some((on, t, _)) if on == screen && Some(t) == over);
        let pointer = Some((screen, Pointer { over, pressed }));
        // Under an open menu the bar doesn't react, so nothing has to be drawn.
        changed |= replace(&mut self.pointer, pointer) && self.menu.is_none();
        let loud = self.loud.filter(|(app, _)| self.is_over(*app));
        changed |= replace(&mut self.loud, loud);
        commands.extend(redraw_if(changed));
        commands
    }

    /// Pulls the icon under the pointer along, once it is clear that this isn't a
    /// click. True if there is something new to draw.
    fn pull(&mut self, screen: usize, x: f32) -> bool {
        if self.drag.is_none() {
            let Some((on, Target::App(app), MouseButton::Left)) = self.pressed else {
                return false;
            };
            let place = self.screens.get(on).and_then(|(_, bar)| bar.rect_of(Target::App(app)));
            let far = (x - self.pressed_at).abs() >= DRAG_AFTER;
            let Some(place) = place.filter(|_| on == screen && far) else { return false };
            let grip = place.x + place.width / 2.0 - self.pressed_at;
            self.drag = Some(Drag { screen, app, grip, x: x + grip, changed: false });
        }
        let Some(mut drag) = self.drag.filter(|d| d.screen == screen) else { return false };
        // Another icon makes room when the edge of this one passes its middle. Back
        // and forth have the same limit, so the two can't swap without an end.
        while let Some((here, group)) = self.apps.neighbors(drag.app) {
            let Some((_, bar)) = self.screens.get(screen) else { break };
            let place = |index: usize| bar.rect_of(Target::App(self.apps.list[index].id));
            let (Some(first), Some(last)) = (place(group.start), place(group.end - 1)) else {
                break;
            };
            let Some(own) = place(here) else { break };
            let half = own.width / 2.0;
            // Not `clamp`: with one icon, rounding can put the ends the wrong way round.
            drag.x = (x + drag.grip).min(last.x + last.width - half).max(first.x + half);
            let middle = |index: usize| place(index).map(|r| r.x + r.width / 2.0);
            let left = here.checked_sub(1).filter(|i| group.contains(i));
            let right = Some(here + 1).filter(|i| group.contains(i));
            let next = left
                .filter(|i| middle(*i).is_some_and(|m| drag.x - half < m))
                .or(right.filter(|i| middle(*i).is_some_and(|m| drag.x + half > m)));
            let Some(next) = next else { break };
            // The pins are the first apps, in the same order.
            if self.apps.list[here].pin.is_some() {
                self.pins.swap(here, next);
                drag.changed = true;
            }
            self.apps.list.swap(here, next);
            self.arrange();
        }
        self.drag = Some(drag);
        true
    }

    /// The icon stays where it is now.
    fn let_go(&mut self) -> Vec<Command> {
        match self.drag.take() {
            Some(Drag { changed: true, .. }) => {
                vec![Command::SavePins(self.pins.clone()), Command::Redraw]
            }
            Some(_) => vec![Command::Redraw],
            None => vec![],
        }
    }

    /// The pointer is over this app's icon, on the bar or in a folder.
    fn is_over(&self, app: u64) -> bool {
        let on_bar = self.pointer.and_then(|(_, pointer)| pointer.over);
        let in_folder = self.panel.as_ref().and_then(|p| p.touch.over.as_ref());
        on_bar == Some(Target::App(app)) || in_folder == Some(&Hit::App(app))
    }

    /// Nothing is carried over the bar any more.
    fn put_down(&mut self) -> Vec<Command> {
        self.carried = false;
        self.pointer = None;
        // Only this opened it.
        let mut commands = self.close_all();
        commands.push(Command::Redraw);
        commands
    }

    /// What is under the pointer on the bar itself, not on something above it.
    fn target_at(&self, screen: usize, x: f32, y: f32) -> Option<Target> {
        let (place, bar) = self.screens.get(screen)?;
        if self.settings.side_strip && edge(&area(place)).contains(x, y) {
            return Some(Target::Edge);
        }
        if let Some(target) = bar.target_at(x, y) {
            return Some(target);
        }
        let is_open = matches!(self.pointer, Some((s, p)) if s == screen
            && p.over == Some(Target::Corner));
        if self.settings.quick_note && corner(&area(place), is_open).contains(x, y) {
            return Some(Target::Corner);
        }
        if self.panel_on(screen).is_some_and(|c| c.rect.contains(x, y)) {
            return None; // The panel lies above the buttons.
        }
        self.titles_on(screen)?.button_at(x, y).map(Target::Title)
    }

    fn press(&mut self, screen: usize, x: f32, y: f32, button: MouseButton) -> Vec<Command> {
        if self.drag.is_some() {
            return vec![]; // Another button, while an icon is being pulled.
        }
        self.moved(screen, x, y);
        let on_menu =
            self.menu.as_ref().is_some_and(|m| m.screen == screen && m.menu.rect.contains(x, y));
        if !on_menu && self.panel_on(screen).is_some_and(|c| c.rect.contains(x, y)) {
            let mut commands = Vec::new();
            if self.has_entry_menu() {
                commands = self.close_menu();
                if button == MouseButton::Left {
                    // This click was only for the menu.
                    return commands;
                }
            }
            if button == MouseButton::Left {
                let (count, time, (left, top)) = self.clicks;
                let again = self.now.saturating_sub(time) < DOUBLE_CLICK
                    && (x - left).abs().max((y - top).abs()) < 4.0;
                let count = if again { count % 3 + 1 } else { 1 };
                self.clicks = (count, self.now, (x, y));
                let over = self.panel.as_ref().and_then(|p| p.touch.over.clone());
                if let Some(hit) = over.as_ref().filter(|h| h.is_text()) {
                    commands.extend(self.press_text(hit));
                }
                if let Some(open) = &mut self.panel {
                    open.touch.held = over;
                }
            }
            // A slider jumps to the pointer right away.
            commands.extend(self.moved(screen, x, y));
            commands.push(Command::Redraw);
            return commands;
        }
        let target = self.target_at(screen, x, y).filter(|_| !on_menu);
        let mut commands = Vec::new();
        if let Some(target) = target {
            let same = |m: &OpenMenu| {
                let opens = button == MouseButton::Right || target == Target::Window;
                m.entry.is_none() && m.screen == screen && m.target == target && opens
            };
            // A second click on the same thing closes its menu for good.
            let closes = self.menu.as_ref().is_some_and(same)
                || self.open_kind().is_some_and(|kind| kind.belongs_to(target));
            commands = self.close_all();
            if let Target::App(app) = target {
                self.clicked = Some(app);
            }
            self.pressed = (!closes).then_some((screen, target, button));
            self.pressed_at = x;
        }
        if let Some((_, pointer)) = &mut self.pointer {
            pointer.pressed = self.pressed.is_some() && button == MouseButton::Left;
        }
        commands.push(Command::Redraw);
        commands
    }

    fn release(&mut self, screen: usize, x: f32, y: f32, button: MouseButton) -> Vec<Command> {
        if self.drag.is_some() {
            if button != MouseButton::Left {
                return vec![];
            }
            self.pressed = None;
            let mut commands = self.let_go();
            commands.extend(self.moved(screen, x, y));
            return commands;
        }
        if button == MouseButton::Left {
            if let Some(answer) = self.prompt_on(screen).and_then(|p| p.button_at(x, y)) {
                return self.answer(answer);
            }
            if let Some(open) = self.menu.as_ref().filter(|m| m.screen == screen)
                && let Some(action) = open.menu.row_at(x, y).and_then(|row| open.menu.action(row))
            {
                let action = action.clone();
                if let (Action::End(_), Some(open @ OpenMenu { sure: false, .. })) =
                    (&action, &mut self.menu)
                {
                    open.sure = true;
                    self.fill_menu();
                    return vec![Command::Redraw];
                }
                let mut commands = self.close_menu();
                commands.extend(self.act(action, screen));
                return commands;
            }
            if let Some(held) = self.panel.as_mut().and_then(|p| p.touch.held.take()) {
                let over = self.panel.as_ref().and_then(|p| p.touch.over.clone());
                let mut commands = Vec::new();
                if held.is_slider() || over.as_ref() == Some(&held) {
                    commands = self.act_in_panel(&held);
                }
                commands.extend(self.moved(screen, x, y));
                commands.extend(self.redraw());
                return commands;
            }
        }
        if button == MouseButton::Right
            && !self.has_entry_menu()
            && let Some(Hit::Entry(index)) =
                self.panel_on(screen).and_then(|c| c.hit_at(x, y).cloned())
        {
            return self.open_entry_menu(index, x, y);
        }
        if button == MouseButton::Right
            && let Some(Hit::App(app)) = self.panel_on(screen).and_then(|c| c.hit_at(x, y).cloned())
        {
            // The menu takes the place of the folder.
            let mut commands = self.close_all();
            commands.extend(self.open_menu(screen, Target::App(app), x, y));
            return commands;
        }
        let pressed = self.pressed.take();
        if let Some((_, pointer)) = &mut self.pointer {
            pointer.pressed = false;
        }
        let mut commands = vec![Command::Redraw];
        let over = self.target_at(screen, x, y);
        // Pulling the pointer away before letting go cancels the click.
        if let (Some((on, target, with)), Some(over)) = (pressed, over)
            && (on, target, with) == (screen, over, button)
        {
            commands.extend(match (button, target) {
                (MouseButton::Left, Target::App(app)) => self.click(app, Some(screen)),
                (MouseButton::Middle, Target::App(app)) => self.start(app),
                (MouseButton::Left, Target::Pill) if self.pill.quiet() => self.redraw(),
                (MouseButton::Left, Target::Pill) => self.open_panel(screen, Kind::Pill),
                (MouseButton::Left, Target::Status) => self.open_panel(screen, Kind::Quick),
                (MouseButton::Left, Target::Clock) => self.open_panel(screen, Kind::Day),
                (MouseButton::Left, Target::Start) => self.toggle_start(Some(screen)),
                (MouseButton::Left, Target::Corner) => self.open_panel(screen, Kind::Note),
                (MouseButton::Left, Target::Title(button)) => {
                    let window = self.front.window;
                    vec![Command::Ask(match button {
                        titles::Button::Minimize => Request::Minimize(window),
                        titles::Button::Size if self.front.maximized => Request::Restore(window),
                        titles::Button::Size => Request::Maximize(window),
                        titles::Button::Close => Request::Close(vec![window]),
                    })]
                }
                (MouseButton::Right, Target::Corner | Target::Title(_)) => vec![],
                (MouseButton::Left, Target::Window) | (MouseButton::Right, _) => {
                    self.open_menu(screen, target, x, y)
                }
                _ => vec![],
            });
        }
        commands
    }

    fn answer(&mut self, button: Button) -> Vec<Command> {
        let Some((question, _)) = self.prompt.take() else { return vec![] };
        let mut commands = match (question, button) {
            (Question::Keep(_), Button::Yes) => vec![Command::Keep],
            (Question::Keep(_), Button::No) => vec![Command::Undo],
            (Question::Update { .. }, Button::Yes) => vec![Command::Update],
            (Question::Stuck, Button::Yes) => {
                vec![Command::Ask(Request::Start { app: None, target: WEBSITE.into() })]
            }
            (_, Button::No) => vec![],
        };
        commands.push(Command::Redraw);
        commands
    }

    /// Without a `screen`, a key was pressed.
    fn click(&mut self, app: u64, screen: Option<usize>) -> Vec<Command> {
        let Some(found) = self.apps.get(app) else { return vec![] };
        if found.is_folder() {
            let kind = Kind::Folder(app);
            return match screen {
                Some(screen) => self.open_panel(screen, kind),
                None => self.open_on_main(kind),
            };
        }
        match click(found, self.front.window) {
            ClickAction::Start(_) => self.start(app),
            ClickAction::Focus(window) => vec![Command::Ask(Request::Focus(window))],
            ClickAction::Minimize(window) => vec![Command::Ask(Request::Minimize(window))],
            ClickAction::Nothing => vec![],
        }
    }

    fn start(&mut self, app: u64) -> Vec<Command> {
        let target = self.apps.get(app).and_then(App::target);
        target.map(|target| self.start_with(app, target)).unwrap_or_default()
    }

    /// Opens a window of this app in another way than usual.
    fn start_with(&mut self, app: u64, target: Launch) -> Vec<Command> {
        let Some(found) = self.apps.get(app) else { return vec![] };
        let windows = found.windows.len();
        self.starting.retain(|s| s.app != app);
        self.starting.push(Starting { app, windows, hops: MOST_HOPS });
        let mut commands = vec![Command::Ask(Request::Start { app: Some(app), target })];
        commands.extend(self.hop(app));
        commands.push(Command::Beat(true));
        commands.extend(self.count(app, true));
        commands
    }

    /// The icon of the app jumps, or the folder that it is in.
    fn hop(&self, app: u64) -> Vec<Command> {
        let shown = self.apps.get(self.apps.place_of(app));
        shown.map(|a| Bar::icon_ids(a).into_iter().map(Command::Hop).collect()).unwrap_or_default()
    }

    /// Counts that an app was used, for the row at the top of Start. One that the
    /// user `chose` here always counts. Its first window follows a moment later,
    /// and so do the windows of an app that changes them while it starts.
    fn count(&mut self, app: u64, chose: bool) -> Option<Command> {
        let pin = self.apps.get(app).filter(|_| self.settings.most_used)?.to_pin()?;
        let open = self.start.entry_of(&pin)?.open.clone();
        self.count_entry(open, chose)
    }

    fn count_entry(&mut self, open: String, chose: bool) -> Option<Command> {
        let last = self.counted.insert(open.clone(), self.now);
        if !chose && last.is_some_and(|last| self.now.saturating_sub(last) < COUNTS_ONCE) {
            return None;
        }
        self.start.usage.add(&open);
        Some(Command::SaveUsage(self.start.usage.to_text()))
    }

    /// What is open when the bar starts counts once, if it never did. So the row
    /// has something in it from the beginning.
    fn count_what_is_open(&mut self) -> Vec<Command> {
        if self.counts || self.windows.is_empty() || !self.start.has_apps() {
            return vec![];
        }
        self.counts = true;
        let known = |app: &App| {
            let open = &self.start.entry_of(&app.to_pin()?)?.open;
            (self.start.usage.count(open) > 0).then_some(app.id)
        };
        let open = self.apps.list.iter().filter(|a| !a.windows.is_empty());
        let new: Vec<_> = open.filter(|a| known(a).is_none()).map(|a| a.id).collect();
        self.count_all(new)
    }

    fn count_all(&mut self, apps: Vec<u64>) -> Vec<Command> {
        let mut save = None;
        for app in apps {
            // The last text has all of them in it.
            save = self.count(app, false).or(save);
        }
        save.into_iter().collect()
    }

    fn beat(&mut self) -> Vec<Command> {
        self.starting.retain_mut(|s| {
            s.hops -= 1;
            s.hops > 0
        });
        let mut commands: Vec<_> = self.starting.iter().flat_map(|s| self.hop(s.app)).collect();
        commands.extend(self.stop_beat());
        commands
    }

    fn stop_beat(&self) -> Vec<Command> {
        if self.starting.is_empty() { vec![Command::Beat(false)] } else { vec![] }
    }

    fn act(&mut self, action: Action, screen: usize) -> Vec<Command> {
        match action {
            Action::Focus(window) => vec![Command::Ask(Request::Focus(window))],
            Action::OpenFile(file) => {
                vec![Command::Ask(Request::Start { app: None, target: file.into() })]
            }
            Action::Start(app) => self.start(app),
            Action::Private(app) => {
                let target = self.apps.get(app).and_then(App::private_window);
                target.map(|target| self.start_with(app, target)).unwrap_or_default()
            }
            Action::Admin(app) => {
                let Some(target) = self.apps.get(app).and_then(|a| a.target()) else {
                    return vec![];
                };
                let mut commands = vec![Command::Ask(Request::Elevate(target))];
                commands.extend(self.count(app, true));
                commands
            }
            Action::Open(entry) => self.step(Step::Open(entry)),
            Action::OpenAdmin(entry) => self.step(Step::Admin(entry)),
            Action::Show(file) => self.leave_with(Request::Show(file)),
            Action::Properties(file) => self.leave_with(Request::Properties(file)),
            Action::PinEntry(entry) => self.pin_entry(&entry),
            Action::Pin(app) => {
                let Some(pin) = self.apps.get(app).and_then(|a| a.to_pin()) else {
                    return vec![];
                };
                self.pins.push(pin);
                self.pins_changed()
            }
            Action::KeepProfile(app) => {
                let found =
                    self.apps.get(app).and_then(|a| Some((a.pin.clone()?, a.pin_with_profile()?)));
                let Some((old, new)) = found else { return vec![] };
                replace_pin(&mut self.pins, &old, &new);
                // It has another picture now.
                self.apps.list.iter_mut().filter(|a| a.id == app).for_each(|a| a.asked = false);
                self.pins_changed()
            }
            Action::Unpin(app) => {
                let Some(pin) = self.pin_of(app) else { return vec![] };
                unpin(&mut self.pins, |p| *p == pin);
                self.pins_changed()
            }
            Action::OpenFolder(folder) => self.open_panel(screen, Kind::Folder(folder)),
            Action::RenameFolder(folder) => self.open_panel(screen, Kind::Rename(folder)),
            Action::NewFolder(app) => {
                let Some(pin) = self.pin_of(app) else { return vec![] };
                wrap_pin(&mut self.pins, &pin);
                let mut commands = self.pins_changed();
                // A folder needs a name, so the field for it is open already.
                if let Some(folder) = self.apps.get(app).and_then(|a| a.folder) {
                    commands.extend(self.open_panel(screen, Kind::Rename(folder)));
                }
                commands
            }
            Action::MoveTo(app, folder) => {
                let (Some(pin), Some(folder)) = (self.pin_of(app), self.pin_of(folder)) else {
                    return vec![];
                };
                move_pin(&mut self.pins, &pin, Some(&folder));
                self.pins_changed()
            }
            Action::TakeOut(app) => {
                let Some(pin) = self.pin_of(app) else { return vec![] };
                move_pin(&mut self.pins, &pin, None);
                self.pins_changed()
            }
            Action::Unfold(folder) => {
                let Some(folder) = self.pin_of(folder) else { return vec![] };
                unwrap_pin(&mut self.pins, &folder);
                self.pins_changed()
            }
            Action::Minimize(window) => vec![Command::Ask(Request::Minimize(window))],
            Action::Maximize(window) => vec![Command::Ask(Request::Maximize(window))],
            Action::Restore(window) => vec![Command::Ask(Request::Restore(window))],
            Action::CloseWindow(window) => vec![Command::Ask(Request::Close(vec![window]))],
            Action::Close(app) => {
                let windows = self.apps.get(app).map(|a| a.windows.iter().map(|w| w.handle));
                let windows = windows.map(Iterator::collect).unwrap_or_default();
                vec![Command::Ask(Request::Close(windows))]
            }
            Action::End(app) => {
                let windows = self.apps.get(app).map(|a| a.windows.iter().map(|w| w.handle));
                let windows = windows.map(Iterator::collect).unwrap_or_default();
                vec![Command::Ask(Request::End(windows))]
            }
            Action::Overview => self.open_list(false, false),
            Action::Clips => self.open_panel(screen, Kind::Clips),
            Action::OpenSettings => self.open_panel(screen, Kind::Options),
            Action::Update => vec![Command::Update],
            Action::GoBack => vec![Command::Undo],
            Action::Quit => vec![Command::Exit],
        }
    }

    fn pin_of(&self, app: u64) -> Option<Pin> {
        self.apps.get(app)?.pin.clone()
    }

    fn pins_changed(&mut self) -> Vec<Command> {
        let mut commands = vec![Command::SavePins(self.pins.clone())];
        commands.extend(self.set_windows(self.windows.clone(), true));
        commands
    }

    fn set_windows(&mut self, windows: Vec<WindowInfo>, pins_changed: bool) -> Vec<Command> {
        // Reading them again for a menu often finds nothing new.
        if windows == self.windows && !pins_changed {
            return vec![];
        }
        self.windows = windows;
        let is_open = |a: &&App| !a.windows.is_empty();
        let before: Vec<_> = self.apps.list.iter().filter(is_open).map(|a| a.id).collect();
        self.apps.update(&self.pins, self.windows.clone());
        self.drag = self.drag.filter(|drag| self.apps.get(drag.app).is_some());
        let opened = self.apps.list.iter().filter(is_open).map(|a| a.id);
        let opened: Vec<_> = opened.filter(|id| self.counts && !before.contains(id)).collect();
        let was_starting = !self.starting.is_empty();
        self.starting
            .retain(|s| self.apps.get(s.app).is_some_and(|a| a.windows.len() <= s.windows));
        let mut commands = self.load_icons(false);
        commands.extend(self.count_what_is_open());
        commands.extend(self.count_all(opened));
        if was_starting {
            commands.extend(self.stop_beat());
        }
        commands.extend(self.look_for_games());
        if self.menu.as_ref().is_some_and(|m| m.app.is_some_and(|a| self.apps.get(a).is_none())) {
            commands.extend(self.close_menu());
        }
        self.fill_menu();
        let nothing_left = match self.open_kind() {
            Some(Kind::Preview(app)) => self.apps.get(app).is_none_or(|a| a.windows.is_empty()),
            Some(Kind::Folder(folder) | Kind::Rename(folder)) => self.apps.get(folder).is_none(),
            Some(Kind::Strip | Kind::Switcher) => self.windows.is_empty(),
            _ => false,
        };
        if nothing_left {
            commands.extend(self.close_panel());
        }
        commands.extend(self.redraw());
        commands
    }

    /// The bar stays away from the first moment of a full-screen game until its
    /// last window is gone, also while the user is briefly somewhere else.
    fn look_for_games(&mut self) -> Vec<Command> {
        let was = self.game.is_some();
        if let Some(game) = &self.game
            && !self.windows.iter().any(|w| w.exe.eq_ignore_ascii_case(game))
        {
            self.game = None;
        }
        if self.game.is_none()
            && self.screens.iter().any(|(s, _)| self.front.covers(s.whole))
            && let Some(window) = self.windows.iter().find(|w| w.handle == self.front.window)
            && self.settings.is_game(&window.exe)
        {
            self.game = Some(window.exe.clone());
        }
        match (was, self.game.is_some()) {
            (false, true) => {
                let mut commands = self.close_all();
                commands.push(Command::Playing(true));
                commands
            }
            (true, false) => vec![Command::Playing(false)],
            _ => vec![],
        }
    }

    /// The finest scaling of all monitors. Pictures are loaded for that one.
    pub fn finest_dpi(&self) -> u32 {
        self.screens.iter().map(|(s, _)| s.dpi).max().unwrap_or(96)
    }

    /// Size in pixels of an icon at rest, on the monitor with the most pixels.
    fn icon_pixels(&self) -> u32 {
        let dpi = self.finest_dpi();
        to_pixels(self.style.icon, dpi).max(16) as u32
    }

    fn load_icons(&mut self, again: bool) -> Vec<Command> {
        let size = self.icon_pixels();
        let apps = self.apps.list.iter_mut().filter(|a| !a.is_folder());
        let missing = apps.filter(|a| again || !a.asked);
        missing
            .map(|app| {
                app.asked = true;
                Command::Ask(Request::Load {
                    app: app.id,
                    target: app.target().map(|t| t.open),
                    icon: app.icon().map(String::from),
                    app_id: app.app_id.clone(),
                    window: app.windows.first().map_or(0, |w| w.handle),
                    size,
                })
            })
            .collect()
    }

    fn loaded(&mut self, id: u64, picture: Option<Picture>, name: Option<String>) -> Vec<Command> {
        let Some(app) = self.apps.list.iter_mut().find(|a| a.id == id) else { return vec![] };
        // A pin keeps the name that the user knows.
        if let Some(name) = name.filter(|_| app.pin.is_none() && app.relaunch().is_none()) {
            app.name = name;
        }
        let mut commands = Vec::new();
        if let Some(picture) = picture {
            self.images += 1;
            let id = ImageId(self.images);
            commands.push(Command::Image { id, picture, replaces: app.image.replace(id) });
        }
        commands.extend(self.redraw());
        commands
    }

    fn open_menu(&mut self, screen: usize, target: Target, x: f32, y: f32) -> Vec<Command> {
        let Some((place, bar)) = self.screens.get(screen) else { return vec![] };
        let app = match target {
            Target::App(app) => Some(app),
            Target::Window => self.front_window().map(|(app, _)| app.id),
            _ => None,
        };
        let middle = match (bar.rect_of(target), target) {
            (Some(r), Target::App(_)) => r.x + r.width / 2.0,
            // Its left edge is where the name begins.
            (Some(r), Target::Window) => r.x,
            _ => x,
        };
        let area = area(place);
        let at_top = y < area.top + STRIP && bar.strip.is_some();
        let anchor = match at_top {
            true => Anchor::Below(area.top + STRIP + 4.0),
            false => Anchor::Above(bar.top() - 12.0),
        };
        let rows = self.rows(target, &[], false);
        let menu = Menu::place(rows, middle, anchor, area, &*self.measure);
        let (recent, over, sure, entry) = (Vec::new(), None, false, None);
        self.menu =
            Some(OpenMenu { screen, menu, target, app, entry, middle, anchor, recent, over, sure });
        let mut commands = Vec::new();
        if let Some(app) = app.and_then(|id| self.apps.get(id)) {
            commands.push(Command::ReadWindows);
            if let Some(app_id) = app.app_id.clone().filter(|_| target != Target::Window) {
                commands.push(Command::Ask(Request::Recent { app: app.id, app_id }));
            }
        }
        commands.push(Command::Redraw);
        commands
    }

    fn rows(&self, target: Target, recent: &[RecentFile], sure: bool) -> Vec<Row> {
        match (target, self.front_window()) {
            (Target::App(id), _) if let Some(app) = self.apps.get(id) => {
                if app.is_folder() {
                    return folder_menu(app);
                }
                let folders = self.apps.on_bar().iter().filter(|a| a.is_folder());
                let folders = Some(folders.map(|a| (a.id, a.name.as_str())).collect());
                app_menu(app, &Around { recent, sure, admin: self.can_be_admin(app), folders })
            }
            (Target::Window, Some((app, window))) => {
                let admin = self.can_be_admin(app);
                window_menu(app, window.handle, self.front.maximized, sure, admin)
            }
            _ => bar_menu(self.can_undo, self.settings.clipboard, self.updates.ready()),
        }
    }

    /// Start knows more about an app than its window tells.
    fn can_be_admin(&self, app: &App) -> bool {
        let entry = app.to_pin().and_then(|pin| self.start.entry_of(&pin));
        entry.map_or(app.program().is_some(), |entry| entry.admin)
    }

    /// Writes the open menu again, after its app has changed.
    fn fill_menu(&mut self) {
        let Some(open) = &self.menu else { return };
        let Some((place, _)) = self.screens.get(open.screen) else { return };
        let rows = match &open.entry {
            Some(entry) => self.entry_rows(entry),
            None => self.rows(open.target, &open.recent, open.sure),
        };
        let menu = Menu::place(rows, open.middle, open.anchor, area(place), &*self.measure);
        if let Some(open) = &mut self.menu {
            // The rows moved, so something else can be under the pointer now.
            open.over = open.over.and(menu.row_at(self.pointer_at.0, self.pointer_at.1));
            open.menu = menu;
        }
    }

    fn close_menu(&mut self) -> Vec<Command> {
        match self.menu.take() {
            Some(_) => vec![Command::Redraw],
            None => vec![],
        }
    }
}

/// The part of the left edge that brings out the strip.
fn edge(area: &Area) -> DipRect {
    DipRect::new(area.left, area.bottom * 0.2, 2.0, area.bottom * 0.6)
}

/// The place that listens for the quick note. It is tiny until the pointer is
/// there, so the window below keeps nearly all of its corner.
fn corner(area: &Area, open: bool) -> DipRect {
    let size = if open { 54.0 } else { 6.0 };
    DipRect::new(area.right - size, area.bottom - size, size, size)
}

fn corner_tile(area: &Area) -> DipRect {
    DipRect::new(area.right - 50.0, area.bottom - 50.0, 42.0, 42.0)
}

/// What the round buttons draw, and where they listen.
fn titles_input(
    titles: Option<Titles>,
    draw: impl FnOnce(&Titles) -> Vec<Node>,
) -> (Vec<Node>, Option<DipRect>) {
    titles.map(|t| (draw(&t), Some(t.rect))).unwrap_or_default()
}

fn redraw_if(changed: bool) -> Vec<Command> {
    if changed { vec![Command::Redraw] } else { vec![] }
}

/// True if the value is a different one now.
fn replace<T: PartialEq>(place: &mut T, new: T) -> bool {
    let changed = *place != new;
    *place = new;
    changed
}

fn style(settings: &Settings) -> Style {
    let style = Style::get(settings.style)
        .with(settings.marks, settings.corners, settings.glass)
        .scaled(settings.size as f32 / 100.0);
    let growth = if settings.grow_icons { style.growth } else { 0.0 };
    Style { growth, place: settings.bar_place, sign: settings.start_sign, ..style }
}

fn palette(settings: &Settings, look: Look) -> Palette {
    let palette = settings.theme.palette(look.dark, settings.accent.color(), look.accent);
    Palette { solid: !look.transparency, ..palette }
}

fn area(screen: &Screen) -> Area {
    Area {
        left: 0.0,
        right: to_dip(screen.whole.width, screen.dpi),
        top: to_dip(screen.top - screen.whole.y, screen.dpi),
        bottom: to_dip(screen.bottom - screen.whole.y, screen.dpi),
        owned: screen.owned,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Hit;
    use crate::color::DEFAULT_ACCENT;
    use crate::frame::{Content, Estimate};
    use crate::theme::Theme;
    use crate::titles::Can;
    use crate::update::Version;

    const SCREEN: Screen = Screen {
        whole: PixelRect { x: 0, y: 0, width: 1920, height: 1200 },
        dpi: 120,
        primary: true,
        top: 0,
        bottom: 1200,
        owned: false,
        room: false,
    };
    const SECOND: Screen = Screen {
        whole: PixelRect { x: 1920, y: 0, width: 2560, height: 1440 },
        dpi: 96,
        primary: false,
        top: 0,
        bottom: 1440,
        owned: false,
        room: false,
    };

    fn start(mode: Mode, trial: bool) -> (State, Vec<Command>) {
        let pin = |n: u32| Pin {
            name: format!("Pin {n}"),
            open: format!("c:\\pin{n}.lnk"),
            exe: Some(format!("c:\\pin{n}.exe")),
            ..Pin::default()
        };
        State::new(Setup {
            mode,
            trial,
            can_undo: trial,
            settings: Settings {
                games: vec!["game.exe".into()],
                top_strip: false,
                quick_note: false,
                ..Default::default()
            },
            pins: vec![pin(1), pin(2)],
            usage: Usage::default(),
            note: String::new(),
            look: Look { dark: true, animations: true, transparency: true, accent: DEFAULT_ACCENT },
            clock: ClockText {
                time: "17:03".into(),
                date: "Sat 26 Dec".into(),
                ..Default::default()
            },
            battery: Fact::Battery(None),
            screens: vec![SCREEN, SECOND],
            updates: Source::Web,
            measure: Rc::new(Estimate),
        })
    }

    fn window(handle: isize, exe: &str) -> WindowInfo {
        WindowInfo {
            handle,
            title: format!("Window {handle}"),
            app_id: None,
            relaunch: None,
            exe: exe.into(),
            minimized: false,
            full: None,
            calling: false,
        }
    }

    fn front(window: isize) -> Event {
        let rect = PixelRect { x: 10, y: 10, width: 500, height: 500 };
        Event::Front(Front { window, rect, ..Default::default() })
    }

    fn middle(r: DipRect) -> (f32, f32) {
        (r.x + r.width / 2.0, r.y + r.height / 2.0)
    }

    fn click_at(state: &mut State, (x, y): (f32, f32), button: MouseButton) -> Vec<Command> {
        state.handle(Event::Pressed { screen: 0, x, y, button }, 0);
        state.handle(Event::Released { screen: 0, x, y, button }, 0)
    }

    fn click_app(state: &mut State, index: usize, button: MouseButton) -> Vec<Command> {
        let target = Target::App(state.apps.list[index].id);
        let place = middle(state.screens[0].1.rect_of(target).unwrap());
        click_at(state, place, button)
    }

    fn choose(state: &mut State, text: &str) -> Vec<Command> {
        let menu = &state.menu.as_ref().unwrap().menu;
        let row = menu
            .rows
            .iter()
            .position(|r| matches!(r, crate::panel::Row::Item(t, _) if t == text))
            .unwrap();
        let x = menu.rect.x + 30.0;
        let mut y = menu.rect.y;
        while menu.row_at(x, y) != Some(row) {
            y += 1.0;
            assert!(y < menu.rect.y + menu.rect.height);
        }
        click_at(state, (x, y), MouseButton::Left)
    }

    fn answer(state: &mut State, button: Button) -> Vec<Command> {
        let prompt = state.prompt_on(0).unwrap();
        let (mut x, y) = (prompt.rect.x, prompt.rect.y + 110.0);
        while prompt.button_at(x, y) != Some(button) {
            x += 1.0;
        }
        click_at(state, (x + 5.0, y), MouseButton::Left)
    }

    #[test]
    fn try_mode_never_touches_the_taskbar_or_the_other_shell() {
        let (mut state, mut commands) = start(Mode::Try, false);
        let events = [
            Event::Second,
            Event::Beat,
            Event::DisplayChanged,
            Event::LookChanged,
            Event::TaskbarCreated,
            Event::TaskbarShown,
            Event::GuardDied,
            Event::PressedElsewhere,
            Event::QuitRequested,
            Event::Windows(vec![window(1, "c:\\pin1.exe"), window(2, "c:\\new.exe")]),
            front(1),
        ];
        for event in events {
            commands.extend(state.handle(event, 0));
        }
        let buttons = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];
        for button in buttons {
            for x in 0..192 {
                commands.extend(click_at(&mut state, (x as f32 * 8.0, 920.0), button));
            }
        }
        for bad in [Command::GiveUp, Command::HideTaskbarAgain, Command::Keep, Command::Undo] {
            assert!(!commands.contains(&bad), "{bad:?}");
        }
    }

    #[test]
    fn nobody_answers_so_it_goes_back() {
        let (mut state, first) = start(Mode::Full, true);
        assert!(first.contains(&Command::Tick(true)));
        for _ in 1..TRIAL_SECONDS {
            assert_eq!(state.handle(Event::Second, 0), [Command::Redraw]);
        }
        assert!(state.handle(Event::Second, 0).contains(&Command::Undo));
    }

    #[test]
    fn keep_and_go_back() {
        let (mut state, _) = start(Mode::Full, true);
        assert!(answer(&mut state, Button::No).contains(&Command::Undo));
        let (mut state, _) = start(Mode::Full, true);
        let commands = answer(&mut state, Button::Yes);
        assert!(commands.contains(&Command::Keep) && commands.contains(&Command::Tick(false)));
        assert!(state.prompt.is_none());
        // Going back stays possible in the bar's own menu.
        let clock = middle(state.screens[0].1.rect_of(Target::Clock).unwrap());
        click_at(&mut state, clock, MouseButton::Right);
        assert!(choose(&mut state, "Go back to WacOS").contains(&Command::Undo));
    }

    #[test]
    fn a_fight_over_the_taskbar_ends_with_our_exit() {
        let (mut state, _) = start(Mode::Full, false);
        for i in 0..RehideLimiter::MAX as u64 {
            assert_eq!(state.handle(Event::TaskbarShown, i * 100), []);
        }
        assert_eq!(state.handle(Event::TaskbarShown, 7000), [Command::GiveUp]);
    }

    #[test]
    fn the_animation_of_explorer_is_not_a_fight() {
        let (mut state, _) = start(Mode::Full, false);
        // Measured: up to 5 times within a second, after each start of Explorer.
        for start in [0, 3000, 6000] {
            let created = state.handle(Event::TaskbarCreated, start);
            assert!(created.contains(&Command::HideTaskbarAgain));
            for i in 0..8 {
                assert_eq!(state.handle(Event::TaskbarShown, start + 100 * i), []);
            }
        }
    }

    #[test]
    fn a_click_starts_focuses_or_minimizes() {
        let (mut state, _) = start(Mode::Try, false);
        let commands = click_app(&mut state, 0, MouseButton::Left);
        let id = state.apps.list[0].id;
        let request = Request::Start { app: Some(id), target: "c:\\pin1.lnk".into() };
        assert!(commands.contains(&Command::Ask(request)));
        assert!(commands.contains(&Command::Beat(true)));

        // The first window ends the hopping.
        let commands = state.handle(Event::Windows(vec![window(5, "c:\\pin1.exe")]), 0);
        assert!(commands.contains(&Command::Beat(false)));
        let commands = click_app(&mut state, 0, MouseButton::Left);
        assert!(commands.contains(&Command::Ask(Request::Focus(5))));
        state.handle(front(5), 0);
        let commands = click_app(&mut state, 0, MouseButton::Left);
        assert!(commands.contains(&Command::Ask(Request::Minimize(5))));
    }

    #[test]
    fn hopping_ends_by_itself() {
        let (mut state, _) = start(Mode::Try, false);
        click_app(&mut state, 1, MouseButton::Left);
        let hops = (0..100)
            .take_while(|_| !state.handle(Event::Beat, 0).contains(&Command::Beat(false)))
            .count();
        assert_eq!(hops, MOST_HOPS as usize - 1);
    }

    #[test]
    fn letting_go_somewhere_else_cancels_the_click() {
        let (mut state, _) = start(Mode::Try, false);
        let target = Target::App(state.apps.list[0].id);
        let (x, y) = middle(state.screens[0].1.rect_of(target).unwrap());
        let button = MouseButton::Left;
        state.handle(Event::Pressed { screen: 0, x, y, button }, 0);
        let got = state.handle(Event::Released { screen: 0, x, y: 100.0, button }, 0);
        assert_eq!(got, [Command::Redraw]);
    }

    #[test]
    fn pinning_and_unpinning_is_saved() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\new.exe")]), 0);
        let id = state.apps.list[2].id;
        click_app(&mut state, 2, MouseButton::Right);
        let commands = choose(&mut state, "Keep on the bar");
        let saved = |commands: &[Command]| {
            commands.iter().find_map(|c| match c {
                Command::SavePins(pins) => Some(pins.len()),
                _ => None,
            })
        };
        assert_eq!(saved(&commands), Some(3));
        assert!(state.menu.is_none());
        state.handle(Event::Windows(vec![]), 0);
        assert_eq!(state.apps.list.len(), 3);
        assert_eq!(state.apps.list[2].id, id);
        click_app(&mut state, 2, MouseButton::Right);
        assert_eq!(saved(&choose(&mut state, "Remove from the bar")), Some(2));
        assert_eq!(state.apps.list.len(), 2);
    }

    #[test]
    fn a_menu_closes_in_every_way() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\pin1.exe")]), 0);
        let ways: [fn(&mut State) -> Vec<Command>; 5] = [
            |s| s.handle(Event::PressedElsewhere, 0),
            |s| s.handle(front(77), 0),
            |s| click_app(s, 0, MouseButton::Right),
            |s| click_app(s, 1, MouseButton::Left),
            |s| s.handle(Event::Screens(vec![SCREEN]), 0),
        ];
        for (index, way) in ways.into_iter().enumerate() {
            let opened = click_app(&mut state, 0, MouseButton::Right);
            assert!(opened.contains(&Command::WatchClicks(true)), "{index}");
            assert_eq!(state.view(0).unwrap().input.len(), 5);
            let place = state.menu.as_ref().unwrap().menu.rect;
            way(&mut state);
            assert!(state.menu.is_none(), "{index}");
            assert!(!state.view(0).unwrap().input.contains(&place));
        }
    }

    fn app_entry(n: u32) -> Entry {
        Entry::app(format!("App {n}"), &format!("id{n}"), Some(format!("c:\\app{n}.exe")))
    }

    fn with_start() -> State {
        let (mut state, first) = start(Mode::Try, false);
        assert!(first.contains(&Command::Ask(Request::Apps)));
        state.handle(Event::Apps((0..40).map(app_entry).collect()), 0);
        let place = middle(state.place_of(0, Target::Start).unwrap());
        let commands = click_at(&mut state, place, MouseButton::Left);
        assert!(commands.contains(&Command::Keys(true)));
        let pictures = |c: &&Command| matches!(c, Command::Ask(Request::Picture { .. }));
        assert_eq!(commands.iter().filter(pictures).count(), 24);
        state
    }

    #[test]
    fn start_takes_the_keyboard_and_gives_it_back_in_every_way() {
        let ways: [fn(&mut State) -> Vec<Command>; 7] = [
            |s| s.handle(Event::Key(Key::Escape), 0),
            |s| s.handle(Event::Key(Key::Enter), 0),
            |s| s.handle(Event::KeysLost, 0),
            |s| s.handle(Event::StartKey, 0),
            |s| s.handle(Event::PressedElsewhere, 0),
            |s| {
                let pill = pill_place(s);
                click_at(s, pill, MouseButton::Left)
            },
            |s| {
                let place = middle(s.place_of(0, Target::Start).unwrap());
                click_at(s, place, MouseButton::Left)
            },
        ];
        for (index, way) in ways.into_iter().enumerate() {
            let mut state = with_start();
            // A press and a release answer separately, so both are looked at.
            assert!(way(&mut state).contains(&Command::Keys(false)) || !state.has_keys, "{index}");
            assert_ne!(state.open_kind(), Some(Kind::Start), "{index}");
            // Late letters go nowhere.
            assert_eq!(state.handle(Event::Typed("x".into()), 0), []);
        }
    }

    fn asked(commands: &[Command]) -> Vec<Request> {
        let asked = |c: &Command| match c {
            Command::Ask(request) => Some(request.clone()),
            _ => None,
        };
        commands.iter().filter_map(asked).collect()
    }

    #[test]
    fn a_right_click_in_start_offers_what_windows_offers() {
        let elevate = Request::Elevate(r"shell:AppsFolder\id1".into());
        let show = Request::Show("c:\\app1.exe".into());
        let properties = Request::Properties("c:\\app1.exe".into());
        let start = Request::Start { app: None, target: r"shell:AppsFolder\id1".into() };
        for (text, wanted) in [
            ("Open", start),
            ("Run as administrator", elevate),
            ("Open file location", show),
            ("Properties", properties),
        ] {
            let mut state = with_start();
            let place = middle(state.place_in_panel(&Hit::Entry(1)).unwrap());
            click_at(&mut state, place, MouseButton::Right);
            assert_eq!(state.open_kind(), Some(Kind::Start), "Start stays open below");
            // The menu lies above the panel, so it has to be drawn later.
            let view = state.view(0).unwrap();
            let at = |id| view.frame.nodes.iter().position(|n| n.id == NodeId::of(id));
            assert!(at("menu").unwrap() > at("search").unwrap_or(0));
            assert!(view.input.contains(&state.menu.as_ref().unwrap().menu.rect));
            let commands = choose(&mut state, text);
            assert_eq!(asked(&commands), [wanted], "{text}");
            assert!(state.menu.is_none() && state.open_kind().is_none(), "{text}");
        }
        let mut state = with_start();
        let place = middle(state.place_in_panel(&Hit::Entry(1)).unwrap());
        click_at(&mut state, place, MouseButton::Right);
        let commands = choose(&mut state, "Keep on the bar");
        assert!(commands.iter().any(|c| matches!(c, Command::SavePins(p) if p.len() == 3)));
        assert_eq!(state.open_kind(), Some(Kind::Start));
    }

    #[test]
    fn a_menu_in_start_closes_first_and_start_later() {
        let open = |state: &mut State, index| {
            let place = middle(state.place_in_panel(&Hit::Entry(index)).unwrap());
            click_at(state, place, MouseButton::Right);
            assert!(state.menu.is_some());
        };
        let mut state = with_start();
        // A click on another app only closes the menu.
        open(&mut state, 1);
        let far = middle(state.place_in_panel(&Hit::Entry(18)).unwrap());
        assert!(asked(&click_at(&mut state, far, MouseButton::Left)).is_empty());
        assert!(state.menu.is_none() && state.open_kind() == Some(Kind::Start));
        // A right click there opens the menu of that one.
        open(&mut state, 1);
        open(&mut state, 18);
        let about = |s: &State| s.menu.as_ref().and_then(|m| m.entry.clone()).unwrap();
        // By the alphabet, "App 25" comes right after 1, 10 to 19, 2 and 20 to 24.
        assert_eq!(about(&state).name, "App 25");
        state.handle(Event::Key(Key::Escape), 0);
        assert!(state.menu.is_none() && state.open_kind() == Some(Kind::Start));
        // With the keys alone.
        state.handle(Event::Key(Key::Home), 0);
        state.handle(Event::Key(Key::Menu), 0);
        state.handle(Event::Key(Key::Down), 0);
        let commands = state.handle(Event::Key(Key::Enter), 0);
        assert_eq!(asked(&commands), [Request::Elevate(r"shell:AppsFolder\id0".into())]);
        // Letters go on with the search, and the wheel scrolls again.
        let mut state = with_start();
        open(&mut state, 1);
        state.handle(Event::Typed("a".into()), 0);
        assert!(state.menu.is_none());
        let mut state = with_start();
        open(&mut state, 1);
        state.handle(Event::Wheel { screen: 0, x: far.0, y: far.1, turns: 1.0 }, 0);
        assert!(state.menu.is_none());
        // Whatever closes Start closes its menu too.
        for event in [Event::KeysLost, Event::StartKey, Event::PressedElsewhere] {
            let mut state = with_start();
            open(&mut state, 1);
            state.handle(event, 0);
            assert!(state.menu.is_none() && state.open_kind().is_none());
        }
    }

    #[test]
    fn a_pulled_icon_changes_the_order_and_is_no_click() {
        let (mut state, _) = start(Mode::Try, false);
        let open = vec![window(8, "c:\\a.exe"), window(9, "c:\\b.exe")];
        state.handle(Event::Windows(open.clone()), 0);
        let order = |state: &State| state.apps.list.iter().map(|a| a.id).collect::<Vec<_>>();
        let before = order(&state);
        let saved = |commands: &[Command]| {
            commands.iter().find_map(|c| match c {
                Command::SavePins(pins) => {
                    Some(pins.iter().map(|p| p.name.clone()).collect::<Vec<_>>())
                }
                _ => None,
            })
        };
        let at = |state: &State, index: usize| {
            let target = Target::App(state.apps.list[index].id);
            middle(state.screens[0].1.rect_of(target).unwrap())
        };
        let button = MouseButton::Left;
        // The first pin goes behind the second one, and not in front of the
        // divider's other side, however far the pointer goes.
        let (from, to) = (at(&state, 0), at(&state, 1));
        state.handle(Event::Pressed { screen: 0, x: from.0, y: from.1, button }, 0);
        state.handle(Event::Moved { screen: 0, x: from.0 + 3.0, y: from.1 }, 0);
        assert_eq!(state.drag, None);
        state.handle(Event::Moved { screen: 0, x: to.0 + 900.0, y: from.1 }, 0);
        assert_eq!(order(&state), [before[1], before[0], before[2], before[3]]);
        // A window that opens meanwhile changes nothing about that.
        state.handle(Event::Windows(open), 0);
        assert_eq!(order(&state)[..2], [before[1], before[0]]);
        // The icon stops at the last place for pins, and is drawn there.
        let held = state.drag.unwrap();
        assert_eq!((held.app, held.x), (before[0], at(&state, 1).0));
        let nodes = state.view(0).unwrap().frame.nodes;
        assert!(nodes.iter().any(|n| n.still && (middle(n.rect).0 - held.x).abs() < 0.5));
        let up = Event::Released { screen: 0, x: to.0 + 900.0, y: from.1, button };
        let commands = state.handle(up, 0);
        assert_eq!(saved(&commands).unwrap(), ["Pin 2", "Pin 1"]);
        assert_eq!(asked(&commands), []);
        assert_eq!((state.drag, state.pressed), (None, None));
        // Open apps change places too, but there is nothing to write down.
        let (from, to) = (at(&state, 3), at(&state, 2));
        state.handle(Event::Pressed { screen: 0, x: from.0, y: from.1, button }, 0);
        state.handle(Event::Moved { screen: 0, x: to.0 - 5.0, y: from.1 }, 0);
        let commands = state.handle(Event::Gone, 0);
        assert_eq!(order(&state), [before[1], before[0], before[3], before[2]]);
        assert_eq!(saved(&commands), None);
        // Only pulled a little and back, it is where it was, and still no click.
        let from = at(&state, 0);
        state.handle(Event::Pressed { screen: 0, x: from.0, y: from.1, button }, 0);
        state.handle(Event::Moved { screen: 0, x: from.0 + 12.0, y: from.1 }, 0);
        let up = Event::Released { screen: 0, x: from.0, y: from.1, button };
        let commands = state.handle(up, 0);
        assert_eq!((saved(&commands), asked(&commands)), (None, vec![]));
    }

    #[test]
    fn a_pin_can_keep_to_the_profile_that_is_open() {
        let (mut state, _) = start(Mode::Try, false);
        let relaunch = crate::apps::Relaunch {
            command: r#""c:\pin1.exe" --profile-directory=Default"#.into(),
            name: "Work - Browser".into(),
            icon: Some("c:\\work.ico,0".into()),
        };
        let open = WindowInfo { relaunch: Some(relaunch), ..window(5, "c:\\pin1.exe") };
        state.handle(Event::Windows(vec![open]), 0);
        let id = state.apps.list[0].id;
        click_app(&mut state, 0, MouseButton::Right);
        let commands = choose(&mut state, "Always open this profile");
        let load = |c: &Command| {
            matches!(c, Command::Ask(Request::Load { app, icon: Some(icon), .. })
                if *app == id && icon == "c:\\work.ico,0")
        };
        assert!(commands.iter().any(load));
        assert!(commands.contains(&Command::SavePins(state.pins.clone())));
        assert_eq!((state.apps.list[0].id, state.apps.list[0].windows.len()), (id, 1));
        state.handle(Event::Windows(vec![]), 0);
        let commands = click_app(&mut state, 0, MouseButton::Left);
        let args = "--profile-directory=Default".to_string();
        let target = Launch { open: "c:\\pin1.exe".into(), args };
        assert_eq!(asked(&commands), [Request::Start { app: Some(id), target }]);
    }

    #[test]
    fn an_icon_offers_to_run_its_app_as_administrator() {
        let (mut state, _) = start(Mode::Try, false);
        click_app(&mut state, 0, MouseButton::Right);
        let commands = choose(&mut state, "Run as administrator");
        assert_eq!(asked(&commands), [Request::Elevate("c:\\pin1.lnk".into())]);
        // Start knows that Windows can't do it for this one.
        let mut entry = Entry::app("Pin 1".into(), "one", Some("c:\\pin1.exe".into()));
        entry.admin = false;
        state.handle(Event::Apps(vec![entry]), 0);
        click_app(&mut state, 0, MouseButton::Right);
        let rows = &state.menu.as_ref().unwrap().menu.rows;
        let has = |text: &str| rows.iter().any(|r| matches!(r, Row::Item(t, _) if t == text));
        assert!(has("Open file location") && !has("Run as administrator"));
    }

    #[test]
    fn an_app_counts_once_each_time_it_is_used() {
        let entry = |n: u32| {
            Entry::app(format!("Pin {n}"), &format!("id{n}"), Some(format!("c:\\pin{n}.exe")))
        };
        let count =
            |state: &State, n: u32| state.start.usage.count(&format!(r"shell:AppsFolder\id{n}"));
        let saves = |commands: &[Command]| {
            commands.iter().filter(|c| matches!(c, Command::SaveUsage(_))).count()
        };
        let one = || window(1, "c:\\pin1.exe");
        let two = || window(2, "c:\\pin2.exe");
        let (mut state, _) = start(Mode::Try, false);
        // What is open already counts once, as soon as the apps are known.
        assert_eq!(saves(&state.handle(Event::Windows(vec![one()]), 0)), 0);
        assert_eq!(saves(&state.handle(Event::Apps(vec![entry(1), entry(2)]), 0)), 1);
        assert_eq!((count(&state, 1), count(&state, 2)), (1, 0));
        state.handle(Event::Apps(vec![entry(1), entry(2)]), 1000);
        assert_eq!(count(&state, 1), 1);
        // A click on the icon counts, and the window that follows doesn't.
        assert_eq!(saves(&click_app(&mut state, 1, MouseButton::Left)), 1);
        let both = || Event::Windows(vec![one(), two()]);
        assert_eq!(saves(&state.handle(both(), 5000)), 0);
        assert_eq!(count(&state, 2), 1);
        // Opened in another way, after it was closed for a while.
        state.handle(Event::Windows(vec![one()]), 10_000);
        assert_eq!(saves(&state.handle(both(), 200_000)), 1);
        assert_eq!((count(&state, 1), count(&state, 2)), (1, 2));
        // Without the row, only what is opened in Start counts, for the search.
        let settings = Settings { most_used: false, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(settings)), 300_000);
        state.handle(Event::Windows(vec![one()]), 400_000);
        assert_eq!(saves(&state.handle(both(), 500_000)), 0);
        assert_eq!(count(&state, 2), 2);
    }

    #[test]
    fn typing_asks_for_files_once_and_enter_opens_the_best_match() {
        let mut state = with_start();
        let find = |commands: &[Command], text: &str| {
            commands.contains(&Command::Ask(Request::Find(text.into())))
        };
        assert!(!find(&state.handle(Event::Typed("a".into()), 0), "a"));
        assert!(find(&state.handle(Event::Typed("pp 7".into()), 0), "app 7"));
        assert!(!find(&state.handle(Event::Typed(" ".into()), 0), "app 7"));
        let commands = state.handle(Event::Key(Key::Enter), 0);
        let target = r"shell:AppsFolder\id7".to_string();
        assert!(
            commands.contains(&Command::Ask(Request::Start { app: None, target: target.into() }))
        );
        assert!(commands.iter().any(|c| matches!(c, Command::SaveUsage(_))));
        assert_eq!(state.start.selected().unwrap().name, "App 7");
        state.handle(Event::StartKey, 0);
        assert_eq!(state.start.selected().unwrap().name, "App 7", "used most, so first");
        // Math goes to the clipboard.
        state.handle(Event::Typed("6*7".into()), 0);
        let commands = state.handle(Event::Key(Key::Enter), 0);
        assert!(commands.contains(&Command::Copy("42".into())));
    }

    #[test]
    fn start_keeps_an_app_on_the_bar() {
        let mut state = with_start();
        let place = place_in_panel(&state, &Hit::Pin);
        let saved = |c: &[Command]| c.iter().any(|c| matches!(c, Command::SavePins(_)));
        assert!(saved(&click_at(&mut state, place, MouseButton::Left)));
        assert_eq!(state.pins.last().unwrap().name, "App 0");
        let place = place_in_panel(&state, &Hit::Pin);
        assert!(saved(&click_at(&mut state, place, MouseButton::Left)));
        assert_eq!(state.pins.len(), 2);
        assert_eq!(state.open_kind(), Some(Kind::Start));
    }

    #[test]
    fn the_hook_learns_when_it_cannot_hear_the_window_in_front() {
        let mut state = with_start();
        let mut told = |window, above| {
            let commands = state.handle(Event::Front(Front { window, above, ..state.front }), 0);
            commands.contains(&Command::Above(above))
        };
        assert!(told(5, true));
        assert!(!told(6, true), "nothing new");
        assert!(told(7, false));
        assert!(!state.is_front_above());
    }

    #[test]
    fn start_does_not_open_over_a_game() {
        let mut state = with_start();
        state.handle(Event::Windows(vec![window(5, "c:\\game.exe")]), 0);
        let game = Front { window: 5, rect: SCREEN.whole, ..Default::default() };
        let commands = state.handle(Event::Front(game), 0);
        assert!(commands.contains(&Command::Keys(false)));
        assert!(commands.contains(&Command::Playing(true)));
        assert_eq!(state.handle(Event::StartKey, 0), []);
    }

    fn point_at_app(state: &mut State, app: u64) -> Vec<Command> {
        let (x, y) = middle(state.place_of(0, Target::App(app)).unwrap());
        state.handle(Event::Moved { screen: 0, x, y }, 0)
    }

    #[test]
    fn a_resting_pointer_shows_the_windows_of_an_app() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\a.exe"), window(6, "c:\\b.exe")]), 0);
        let ids: Vec<_> =
            state.apps.list.iter().filter(|a| a.pin.is_none()).map(|a| a.id).collect();
        let waits = |c: &[Command], ms| c.contains(&Command::Wait(ms));
        assert!(waits(&point_at_app(&mut state, ids[0]), Some(380)));
        // Going away in time cancels it.
        assert!(waits(&state.handle(Event::Gone, 0), None));
        assert_eq!(state.open_kind(), None);
        point_at_app(&mut state, ids[0]);
        state.handle(Event::Waited, 0);
        assert_eq!(state.open_kind(), Some(Kind::Preview(ids[0])));
        let live = state.view(0).unwrap().live;
        assert_eq!(live.iter().map(|l| l.window).collect::<Vec<_>>(), [5]);
        // The next app needs no waiting.
        point_at_app(&mut state, ids[1]);
        assert_eq!(state.open_kind(), Some(Kind::Preview(ids[1])));
        // On the way to the panel the pointer leaves the bar for a moment.
        assert!(waits(&state.handle(Event::Gone, 0), Some(240)));
        let (x, y) = place_in_panel(&state, &Hit::Window(6));
        assert!(waits(&state.handle(Event::Moved { screen: 0, x, y }, 0), None));
        let commands = click_at(&mut state, (x, y), MouseButton::Left);
        assert!(commands.contains(&Command::Ask(Request::Focus(6))));
        assert_eq!(state.open_kind(), None);
        // After a click on the icon, the preview stays away.
        point_at_app(&mut state, ids[0]);
        let place = middle(state.place_of(0, Target::App(ids[0])).unwrap());
        click_at(&mut state, place, MouseButton::Left);
        assert!(!waits(&point_at_app(&mut state, ids[0]), Some(380)));
        state.handle(Event::Waited, 0);
        assert_eq!(state.open_kind(), None);
    }

    #[test]
    fn a_preview_closes_with_the_last_window() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\a.exe")]), 0);
        let app = state.apps.list.iter().find(|a| a.pin.is_none()).unwrap().id;
        point_at_app(&mut state, app);
        state.handle(Event::Waited, 0);
        let (x, y) = place_in_panel(&state, &Hit::Window(5));
        state.handle(Event::Moved { screen: 0, x, y }, 0);
        let place = place_in_panel(&state, &Hit::CloseWindow(5));
        let commands = click_at(&mut state, place, MouseButton::Left);
        assert!(commands.contains(&Command::Ask(Request::Close(vec![5]))));
        assert_eq!(state.open_kind(), Some(Kind::Preview(app)));
        state.handle(Event::Windows(vec![]), 0);
        assert_eq!(state.open_kind(), None);
        state.handle(Event::Waited, 0);
        assert_eq!(state.open_kind(), None);
    }

    #[test]
    fn alt_tab_goes_to_the_window_before_also_above_a_video() {
        let (mut state, _) = start(Mode::Try, false);
        assert!(state.handle(Event::ListOpened { back: false }, 0).contains(&Command::ListClosed));
        let windows = ["c:\\player.exe", "c:\\b.exe", "c:\\c.exe"];
        let windows = windows.iter().zip(5..).map(|(exe, n)| window(n, exe)).collect();
        state.handle(Event::Windows(windows), 0);
        state
            .handle(Event::Front(Front { window: 5, rect: SCREEN.whole, ..Default::default() }), 0);
        assert!(state.view(0).is_none());
        let commands = state.handle(Event::ListOpened { back: false }, 0);
        assert!(commands.contains(&Command::Keys(true)));
        assert_eq!(state.view(0).unwrap().live.len(), 3);
        // The hook has the keys, so losing the focus doesn't matter.
        state.handle(Event::KeysLost, 0);
        state.handle(Event::ListKey(Key::Tab), 0);
        let commands = state.handle(Event::ListChosen, 0);
        let order = |c: &Command| commands.iter().position(|x| x == c).unwrap();
        assert!(order(&Command::HandOver(7)) < order(&Command::Keys(false)));
        order(&Command::Ask(Request::Focus(7)));
        order(&Command::ListClosed);
        assert!(state.view(0).is_none());
        // Win+Tab stays open until something is chosen, and closes on the next one.
        state.handle(Event::Overview, 0);
        state.handle(Event::ListChosen, 0);
        assert_eq!(state.open_kind(), Some(Kind::Switcher));
        state.handle(Event::Overview, 0);
        assert_eq!(state.open_kind(), None);
    }

    fn pill_place(state: &State) -> (f32, f32) {
        middle(state.place_of(0, Target::Pill).unwrap())
    }

    fn place_in_panel(state: &State, hit: &Hit) -> (f32, f32) {
        let canvas = state.panel_on(0).unwrap();
        let r = canvas.rect;
        for y in 0..(r.height as i32 / 4) {
            for x in 0..(r.width as i32 / 4) {
                let place = (r.x + x as f32 * 4.0 + 1.0, r.y + y as f32 * 4.0 + 1.0);
                if canvas.hit_at(place.0, place.1) == Some(hit) {
                    return place;
                }
            }
        }
        panic!("{hit:?} can't be clicked")
    }

    #[test]
    fn a_number_goes_to_that_app_on_the_bar() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(7, "c:\\pin2.exe")]), 0);
        let press = |s: &mut State, place, new| s.handle(Event::Number { place, new }, 0);
        // The first pin isn't open yet, the second one is.
        let target = "c:\\pin1.lnk".to_string();
        let first = Command::Ask(Request::Start { app: Some(1), target: target.into() });
        assert!(press(&mut state, 0, false).contains(&first));
        assert!(press(&mut state, 1, false).contains(&Command::Ask(Request::Focus(7))));
        state.handle(front(7), 0);
        assert!(press(&mut state, 1, false).contains(&Command::Ask(Request::Minimize(7))));
        let target = "c:\\pin2.lnk".to_string();
        let second = Command::Ask(Request::Start { app: Some(2), target: target.into() });
        assert!(press(&mut state, 1, true).contains(&second));
        // There is no tenth app.
        let asks = |c: &Command| matches!(c, Command::Ask(_));
        assert!(!press(&mut state, 9, false).iter().any(asks));
    }

    #[test]
    fn text_is_selected_with_the_pointer_and_copied() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::StartKey, 0);
        state.handle(Event::Typed("low tide".into()), 0);
        let field = place_in_panel(&state, &Hit::Text);
        let (left, y) = (field.0 - 550.0 / 2.0, field.1);
        // `Estimate` makes each letter this wide.
        let letter = 15.0 * 0.55;
        let left = {
            let nodes = state.view(0).unwrap().frame.nodes;
            let words =
                |n: &&Node| matches!(&n.content, Content::Text { text, .. } if text == "low tide");
            let _ = left;
            nodes.iter().find(words).unwrap().rect.x
        };
        let at = |letters: f32| left + letters * letter;
        let button = MouseButton::Left;
        let press = |x, now| (Event::Pressed { screen: 0, x, y, button }, now);
        let release = |x, now| (Event::Released { screen: 0, x, y, button }, now);
        let mut play = |events: Vec<(Event, u64)>| {
            events.into_iter().flat_map(|(e, now)| state.handle(e, now)).collect::<Vec<_>>()
        };
        let commands = play(vec![press(at(4.0), 1000)]);
        assert!(commands.contains(&Command::Beam(true)));
        play(vec![
            (Event::Moved { screen: 0, x: at(1.0), y: y + 90.0 }, 1100),
            release(at(1.0), 1200),
        ]);
        let copied = play(vec![(Event::Key(Key::Copy), 1300)]);
        assert!(copied.contains(&Command::Copy("ow ".into())), "{copied:?}");
        // Moving on without the button changes nothing.
        play(vec![(Event::Moved { screen: 0, x: at(7.0), y }, 1400)]);
        assert!(play(vec![(Event::Key(Key::Copy), 1500)]).contains(&Command::Copy("ow ".into())));
        // Twice for the word, also with a hand that shakes. Three times for all.
        play(vec![press(at(6.0), 3000), release(at(6.0), 3050), press(at(6.0), 3200)]);
        play(vec![(Event::Moved { screen: 0, x: at(6.3), y }, 3210), release(at(6.3), 3250)]);
        assert!(play(vec![(Event::Key(Key::Copy), 3260)]).contains(&Command::Copy("tide".into())));
        play(vec![press(at(6.0), 3400), release(at(6.0), 3450)]);
        let cut = play(vec![(Event::Key(Key::Cut), 3500)]);
        assert!(cut.contains(&Command::Copy("low tide".into())), "{cut:?}");
        // Nothing is left, and an empty selection copies nothing.
        let copied = play(vec![(Event::Key(Key::Copy), 3600), (Event::Key(Key::Cut), 3600)]);
        assert!(!copied.iter().any(|c| matches!(c, Command::Copy(_))));
        let commands = play(vec![(Event::Key(Key::Escape), 3700)]);
        assert!(commands.contains(&Command::Beam(false)));
    }

    #[test]
    fn a_timer_and_a_theme_can_be_typed() {
        let mut state = with_start();
        state.handle(Event::Typed("timer 1:30".into()), 1000);
        let commands = state.handle(Event::Key(Key::Enter), 1000);
        assert!(
            commands.contains(&Command::Tick(true)) && commands.contains(&Command::Keys(false))
        );
        assert_eq!(state.open_kind(), None);
        assert_eq!(state.pill.face(1000), Face::Timer { left: "1:30".into(), paused: false });

        let place = middle(state.place_of(0, Target::Start).unwrap());
        click_at(&mut state, place, MouseButton::Left);
        state.handle(Event::Typed("ember".into()), 1000);
        let commands = state.handle(Event::Key(Key::Enter), 1000);
        assert!(commands.iter().any(|c| matches!(c, Command::SaveSettings(_))));
        assert_eq!(state.settings.theme, Theme::Ember);
        assert_eq!(state.palette.base, Theme::Ember.colors(true).base);
        assert_eq!(state.start.usage, Usage::default(), "neither counts as an app");
    }

    #[test]
    fn quick_settings_change_the_theme_and_keep_the_pc_awake() {
        let (mut state, _) = start(Mode::Try, false);
        let place = middle(state.place_of(0, Target::Status).unwrap());
        click_at(&mut state, place, MouseButton::Left);
        let place = place_in_panel(&state, &Hit::NextTheme);
        click_at(&mut state, place, MouseButton::Left);
        assert_eq!(state.settings.theme, Theme::Dark);
        assert_eq!(state.open_kind(), Some(Kind::Quick), "it stays open");
        let place = place_in_panel(&state, &Hit::Awake);
        for on in [true, false] {
            let commands = click_at(&mut state, place, MouseButton::Left);
            assert!(commands.contains(&Command::KeepAwake(on)));
        }
    }

    #[test]
    fn it_is_light_by_day_and_dark_at_night() {
        let (mut state, _) = start(Mode::Try, false);
        let wish = |on| {
            let settings = Settings { day_night: on, widgets: false, ..Settings::default() };
            Box::new(settings)
        };
        state.handle(Event::Settings(wish(false)), 0);
        let commands = state.handle(Event::Settings(wish(true)), 0);
        let zones = |c: &Command| matches!(c, Command::System(SystemRequest::Zones(_)));
        assert!(commands.iter().any(zones));
        assert!(state.palette.dark, "nobody knows the sun yet, so Windows decides");
        let at = |state: &mut State, hour: u16| {
            let here = crate::cities::Local {
                zone: "GMT Standard Time".into(),
                time: String::new(),
                date: crate::date::Date::new(2026, 12, 26),
                minutes: hour * 60,
                offset: 0,
            };
            state.handle(Event::Fact(Fact::Zones(vec![Some(here)])), 0);
            state.palette.dark
        };
        assert_eq!([3, 12, 20].map(|hour| at(&mut state, hour)), [true, false, true]);
        at(&mut state, 12);
        state.handle(Event::Settings(wish(false)), 0);
        assert!(state.palette.dark, "off again, so Windows decides");
    }

    #[test]
    fn the_pill_opens_a_panel_and_closes_it() {
        let (mut state, _) = start(Mode::Try, false);
        let pill = pill_place(&state);
        let commands = click_at(&mut state, pill, MouseButton::Left);
        assert!(commands.contains(&Command::WatchClicks(true)));
        assert_eq!(state.view(0).unwrap().input.len(), 5);
        // Only on the monitor where the click was.
        assert_eq!(state.view(1).unwrap().input.len(), 4);
        // A second click on the pill closes it, and so does one elsewhere.
        click_at(&mut state, pill, MouseButton::Left);
        assert!(state.panel.is_none());
        click_at(&mut state, pill, MouseButton::Left);
        assert!(state.panel.is_some());
        let commands = state.handle(Event::PressedElsewhere, 0);
        assert!(commands.contains(&Command::WatchClicks(false)) && state.panel.is_none());
    }

    #[test]
    fn buttons_in_the_panel_act_and_sliders_follow_the_pointer() {
        let (mut state, _) = start(Mode::Try, false);
        let volume = Volume { level: 0.5, muted: false };
        state.handle(Event::Volume { volume, flash: false }, 0);
        let pill = pill_place(&state);
        click_at(&mut state, pill, MouseButton::Left);

        let place = place_in_panel(&state, &Hit::StartTimer(5));
        click_at(&mut state, place, MouseButton::Left);
        assert!(matches!(state.face, Face::Timer { .. }));
        let place = place_in_panel(&state, &Hit::StopTimer);
        click_at(&mut state, place, MouseButton::Left);
        assert_eq!(state.face, Face::Idle);

        let (x, y) = place_in_panel(&state, &Hit::Volume);
        let button = MouseButton::Left;
        let level = |commands: &[Command]| {
            commands.iter().find_map(|c| match c {
                Command::Sound(SoundRequest::Volume(level)) => Some(*level),
                _ => None,
            })
        };
        assert!(level(&state.handle(Event::Pressed { screen: 0, x, y, button }, 0)).is_some());
        // The pointer may leave the line and the panel while it holds the slider.
        let far = state.handle(Event::Moved { screen: 0, x: x + 900.0, y: 5.0 }, 0);
        assert_eq!(level(&far), Some(1.0));
        state.handle(Event::Released { screen: 0, x: x + 900.0, y: 5.0, button }, 0);
        let after = state.handle(Event::Moved { screen: 0, x, y }, 0);
        assert_eq!(level(&after), None);
        assert!(state.panel.is_some());
    }

    #[test]
    fn a_new_song_replaces_the_old_picture() {
        let (mut state, _) = start(Mode::Try, false);
        let cover = || Some(Picture { width: 1, height: 1, pixels: vec![0; 4] });
        let song = Song { title: "One".into(), ..Default::default() };
        state.handle(Event::Song(Some(song)), 0);
        assert!(matches!(state.face, Face::Song { .. }));
        let first = state.handle(Event::Cover(cover()), 0);
        assert!(matches!(first[0], Command::Image { replaces: None, .. }));
        let second = state.handle(Event::Cover(cover()), 0);
        assert!(matches!(second[0], Command::Image { replaces: Some(_), .. }));
        let commands = state.handle(Event::Song(None), 0);
        assert!(matches!(commands[0], Command::Forget(_)));
        assert_eq!(state.face, Face::Idle);
    }

    #[test]
    fn a_volume_change_does_not_move_the_icons() {
        let (mut state, _) = start(Mode::Try, false);
        let before = state.view(0).unwrap().input;
        let volume = Volume { level: 0.5, muted: false };
        let commands = state.handle(Event::Volume { volume, flash: true }, 0);
        assert!(commands.contains(&Command::Tick(true)));
        assert_eq!(state.view(0).unwrap().input, before);
    }

    #[test]
    fn recent_files_arrive_later() {
        let (mut state, _) = start(Mode::Try, false);
        click_app(&mut state, 0, MouseButton::Right);
        let app = state.apps.list[0].id;
        let file = RecentFile { name: "notes.txt".into(), path: "c:\\notes.txt".into() };
        state.handle(Event::Recent { app: app + 1, files: vec![file.clone()] }, 0);
        let rows = state.menu.as_ref().unwrap().menu.rows.len();
        state.handle(Event::Recent { app, files: vec![file] }, 0);
        assert!(state.menu.as_ref().unwrap().menu.rows.len() > rows);
        let request = Request::Start { app: None, target: "c:\\notes.txt".into() };
        assert!(choose(&mut state, "notes.txt").contains(&Command::Ask(request)));
    }

    #[test]
    fn a_full_screen_video_hides_only_its_own_monitor() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\video.exe")]), 0);
        let video = Front { window: 5, rect: SECOND.whole, ..Default::default() };
        let commands = state.handle(Event::Front(video), 0);
        assert!(!commands.contains(&Command::Playing(true)));
        assert!(state.view(0).is_some() && state.view(1).is_none());
        state.handle(front(6), 0);
        assert!(state.view(1).is_some());
    }

    #[test]
    fn a_game_keeps_the_bar_away_until_it_ends() {
        let (mut state, _) = start(Mode::Try, false);
        let windows = vec![window(5, "D:\\Games\\GAME.exe"), window(6, "c:\\chat.exe")];
        state.handle(Event::Windows(windows), 0);
        // In a window it is an app like any other.
        assert!(!state.handle(front(5), 0).contains(&Command::Playing(true)));
        let game = Front { window: 5, rect: SCREEN.whole, ..Default::default() };
        assert!(state.handle(Event::Front(game), 0).contains(&Command::Playing(true)));
        assert!(state.view(0).is_none() && state.view(1).is_none());
        state.handle(front(6), 0);
        assert!(state.view(0).is_none());
        let commands = state.handle(Event::Windows(vec![window(6, "c:\\chat.exe")]), 0);
        assert!(commands.contains(&Command::Playing(false)));
        assert!(state.view(0).is_some() && state.view(1).is_some());
    }

    #[test]
    fn every_monitor_gets_the_same_apps_in_its_own_scaling() {
        let (state, _) = start(Mode::Try, false);
        for (index, screen) in [SCREEN, SECOND].iter().enumerate() {
            let view = state.view(index).unwrap();
            let right = to_dip(screen.whole.width, screen.dpi);
            let (first, last) = (view.input[0], *view.input.last().unwrap());
            assert!((first.x - (right - last.x - last.width)).abs() <= 1.0);
            // Start, apps, pill and clock.
            assert_eq!(view.input.len(), 4);
        }
    }

    #[test]
    fn icons_are_asked_for_once_and_replaced_on_a_sharper_monitor() {
        let (mut state, first) = start(Mode::Try, false);
        let asked = |commands: &[Command]| {
            let load = |c: &&Command| matches!(c, Command::Ask(Request::Load { .. }));
            commands.iter().filter(load).count()
        };
        assert_eq!(asked(&first), 2);
        assert_eq!(asked(&state.handle(Event::Windows(vec![window(1, "c:\\x.exe")]), 0)), 1);
        let picture = Picture { width: 1, height: 1, pixels: vec![0; 4] };
        let app = state.apps.list[0].id;
        let loaded = Event::Loaded { app, picture: Some(picture), name: Some("Other".into()) };
        let commands = state.handle(loaded.clone(), 0);
        assert!(matches!(commands[0], Command::Image { replaces: None, .. }));
        assert_eq!(state.apps.list[0].name, "Pin 1");
        let sharp = Screen { dpi: 192, ..SCREEN };
        assert_eq!(asked(&state.handle(Event::Screens(vec![sharp]), 0)), 3);
        let commands = state.handle(loaded, 0);
        assert!(matches!(commands[0], Command::Image { replaces: Some(_), .. }));
    }

    #[test]
    fn panels_stay_on_the_screen_with_every_style_at_every_place() {
        for style in Style::ALL {
            for place in ["left", "center", "right"] {
                for marks in ["line", "ring", "lamp", "name"] {
                    let (mut state, _) = start(Mode::Try, false);
                    let windows = vec![window(1, "c:\\pin1.exe"), window(2, "c:\\new.exe")];
                    state.handle(Event::Windows(windows), 0);
                    state.change("style", style.key().into());
                    state.change("bar_place", place.into());
                    state.change("marks", marks.into());
                    for target in [Target::Start, Target::Status, Target::Clock, Target::Pill] {
                        let at = middle(state.place_of(0, target).unwrap());
                        click_at(&mut state, at, MouseButton::Left);
                        assert!(state.panel.is_some(), "{style:?} {place} {target:?}");
                        // This also checks that every id is there once.
                        let frame = state.view(0).unwrap().frame;
                        let inside = |r: DipRect| r.x >= 0.0 && r.x + r.width <= 1536.0;
                        assert!(frame.nodes.iter().all(|n| inside(n.rect)), "{style:?} {place}");
                        click_at(&mut state, at, MouseButton::Left);
                        assert!(state.panel.is_none(), "{style:?} {place} {target:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn without_transparency_the_glass_is_solid() {
        let (mut state, _) = start(Mode::Try, false);
        let look = Look { transparency: false, ..state.look };
        state.handle(Event::Look(look), 0);
        for node in state.view(0).unwrap().frame.nodes {
            if let Content::Glass(glass) = node.content {
                assert_eq!(glass.tint.a, 1.0);
            }
        }
    }

    fn open_options(state: &mut State) {
        let empty = state.screens[0].1.rect_of(Target::Clock).unwrap();
        click_at(state, middle(empty), MouseButton::Right);
        choose(state, "Settings");
        assert_eq!(state.open_kind(), Some(Kind::Options));
    }

    #[test]
    fn a_change_in_the_settings_window_applies_at_once_and_is_saved() {
        let (mut state, _) = start(Mode::Try, false);
        open_options(&mut state);
        let before = state.style.height;
        let place = place_in_panel(&state, &Hit::StepBy("size", 1));
        let commands = click_at(&mut state, place, MouseButton::Left);
        let saved = commands.iter().find_map(|c| match c {
            Command::SaveSettings(text) => Some(Settings::from_text(text).0),
            _ => None,
        });
        assert_eq!(saved.unwrap().size, 105);
        assert!(state.style.height > before);
        // The bar is higher, so windows need to leave more room.
        assert!(commands.contains(&Command::ReadScreens));

        let place = place_in_panel(&state, &Hit::Group(crate::settings::Group::Keys));
        click_at(&mut state, place, MouseButton::Left);
        let place = place_in_panel(&state, &Hit::Flip("win_key"));
        let commands = click_at(&mut state, place, MouseButton::Left);
        let keys = commands.iter().find_map(|c| match c {
            Command::TakeKeys(keys) => Some(*keys),
            _ => None,
        });
        assert!(!keys.unwrap().win && keys.unwrap().alt_tab);
        // Escape closes the window, and the keyboard goes back.
        assert!(state.handle(Event::Key(Key::Escape), 0).contains(&Command::Keys(false)));
    }

    #[test]
    fn a_file_that_was_changed_by_hand_applies_without_writing_it_again() {
        let (mut state, _) = start(Mode::Try, false);
        let new = Settings { notifications: false, ..state.settings.clone() };
        let commands = state.handle(Event::Settings(Box::new(new)), 0);
        assert!(!commands.iter().any(|c| matches!(c, Command::SaveSettings(_))));
        assert!(!state.settings.notifications);
    }

    #[test]
    fn a_hidden_bar_leaves_a_line_and_comes_back() {
        let (mut state, _) = start(Mode::Try, false);
        let new = Settings { auto_hide: Hiding::Always, ..state.settings.clone() };
        let commands = state.handle(Event::Settings(Box::new(new)), 0);
        assert_eq!(state.reserved(), 0.0);
        assert!(commands.iter().any(|c| matches!(c, Command::Wait(Some(_)))));
        state.handle(Event::Waited, 0);
        let view = state.view(0).unwrap();
        assert_eq!(view.input.len(), 1);
        let line = view.input[0];
        assert!(line.height <= 2.0 && line.width > 1000.0);
        // The pointer touches the edge.
        state.handle(Event::Moved { screen: 0, x: 300.0, y: line.y + 1.0 }, 0);
        assert!(state.view(0).unwrap().input.len() > 1);
        // It stays while a panel is open, also without the pointer.
        let pill = pill_place(&state);
        click_at(&mut state, pill, MouseButton::Left);
        state.handle(Event::Gone, 0);
        state.handle(Event::Waited, 0);
        assert!(state.view(0).unwrap().input.len() > 1);
        state.handle(Event::PressedElsewhere, 0);
        state.handle(Event::Waited, 0);
        assert_eq!(state.view(0).unwrap().input.len(), 1);
    }

    #[test]
    fn a_full_window_hides_only_the_bar_on_its_monitor() {
        let (mut state, _) = start(Mode::Try, false);
        let new = Settings { auto_hide: Hiding::Full, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(new)), 0);
        assert_eq!(state.reserved(), 0.0);
        let shown = |state: &mut State| {
            state.handle(Event::Waited, 0);
            [0, 1].map(|screen| state.view(screen).unwrap().input.len() > 1)
        };
        assert_eq!(shown(&mut state), [true, true], "there is no full window");
        // It sticks out to the next monitor by its invisible border.
        let rect = PixelRect { x: -9, y: -9, width: 1938, height: 1218 };
        let full = WindowInfo { full: Some(rect), ..window(1, "c:\\new.exe") };
        let commands = state.handle(Event::Windows(vec![full.clone()]), 0);
        assert!(commands.iter().any(|c| matches!(c, Command::Wait(Some(_)))));
        assert_eq!(shown(&mut state), [false, true]);
        // The other bar can be used without waking this one.
        state.handle(Event::Moved { screen: 1, x: 300.0, y: 1430.0 }, 0);
        assert_eq!(shown(&mut state), [false, true]);
        // A small window in front of it changes nothing.
        state.handle(Event::Windows(vec![window(2, "c:\\new.exe"), full.clone()]), 0);
        state.handle(front(2), 0);
        assert_eq!(shown(&mut state), [false, true]);
        // The lower edge brings it back for as long as the pointer is there.
        state.handle(Event::Moved { screen: 0, x: 300.0, y: 959.0 }, 0);
        assert_eq!(shown(&mut state), [true, true]);
        state.handle(Event::Gone, 0);
        assert_eq!(shown(&mut state), [false, true]);
        // A panel needs its bar.
        state.handle(Event::StartKey, 0);
        assert_eq!(shown(&mut state), [true, true]);
        state.handle(Event::StartKey, 0);
        assert_eq!(shown(&mut state), [false, true]);
        let small = WindowInfo { minimized: true, ..full };
        state.handle(Event::Windows(vec![small]), 0);
        assert_eq!(shown(&mut state), [true, true]);
    }

    #[test]
    fn copied_texts_are_kept_only_while_the_setting_is_on() {
        let (mut state, first) = start(Mode::Try, false);
        assert!(!first.contains(&Command::WatchClips(true)));
        state.handle(Event::Clip("early".into()), 0);
        let on = Settings { clipboard: true, ..state.settings.clone() };
        let commands = state.handle(Event::Settings(Box::new(on.clone())), 0);
        assert!(commands.contains(&Command::WatchClips(true)));
        state.handle(Event::Clip("one".into()), 0);
        state.handle(Event::Clip("two".into()), 0);
        state.handle(Event::ClipsKey, 0);
        assert_eq!(state.open_kind(), Some(Kind::Clips));
        let place = place_in_panel(&state, &Hit::Clip(1));
        let commands = click_at(&mut state, place, MouseButton::Left);
        assert!(commands.contains(&Command::Copy("one".into())));
        assert_eq!(state.open_kind(), None);
        let off = Settings { clipboard: false, ..on };
        let commands = state.handle(Event::Settings(Box::new(off)), 0);
        assert!(commands.contains(&Command::WatchClips(false)));
        assert_eq!(state.clips.get(0), None);
    }

    #[test]
    fn an_update_waits_for_a_click() {
        let (mut state, first) = start(Mode::Full, false);
        assert!(!first.contains(&Command::LookForUpdate));
        let mut minute = 0;
        let mut pass = |state: &mut State, minutes: usize| {
            let step = |_| {
                minute += 1;
                let time = minute.to_string();
                state.handle(Event::Clock(ClockText { time, ..Default::default() }), 0)
            };
            let all: Vec<_> = (0..minutes).flat_map(step).collect();
            assert!(!all.contains(&Command::Update), "nobody has clicked");
            all.iter().filter(|c| **c == Command::LookForUpdate).count()
        };
        assert_eq!(pass(&mut state, 60), 1);
        // A game isn't disturbed. The notice comes after it.
        let ready = Event::Update(Found::Ready(Version::parse("9.9.9").unwrap()));
        let game = Front { window: 5, rect: SCREEN.whole, ..Default::default() };
        state.handle(Event::Front(game), 0);
        state.handle(ready.clone(), 0);
        assert!(state.prompt.is_none());
        state.handle(front(1), 0);
        let commands = answer(&mut state, Button::No);
        assert_eq!(commands, [Command::Redraw]);
        assert_eq!(pass(&mut state, 100), 0);
        assert!(state.prompt.is_none(), "later isn't today");
        // The menu still has it.
        let clock = middle(state.screens[0].1.rect_of(Target::Clock).unwrap());
        click_at(&mut state, clock, MouseButton::Right);
        assert!(choose(&mut state, "Update to 9.9.9").contains(&Command::Update));
        // The next day it asks again, but not over an open panel.
        state.handle(Event::StartKey, 0);
        state.handle(ready.clone(), 0);
        assert_eq!(state.prompt_on(0), None);
        state.handle(Event::StartKey, 0);
        assert!(answer(&mut state, Button::Yes).contains(&Command::Update));
        // It says so if nothing came of it.
        state.handle(Event::Update(Found::Stuck), 0);
        let open = Request::Start { app: None, target: WEBSITE.into() };
        assert!(answer(&mut state, Button::Yes).contains(&Command::Ask(open)));
        // The switch takes everything away.
        state.handle(ready, 0);
        assert!(state.prompt.is_some());
        let off = Settings { updates: false, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(off)), 0);
        assert!(state.prompt.is_none() && state.updates.ready().is_none());
        assert_eq!(pass(&mut state, 3000), 0);
    }

    #[test]
    fn the_weather_is_asked_for_only_with_the_switch_and_a_place() {
        let (mut state, first) = start(Mode::Try, false);
        let asks = |commands: &[Command]| {
            let weather = |c: &&Command| matches!(c, Command::System(SystemRequest::Weather(_)));
            commands.iter().filter(weather).count()
        };
        assert_eq!(asks(&first), 0);
        let mut minute = 0;
        let mut clock = || {
            minute += 1;
            Event::Clock(ClockText { time: minute.to_string(), ..Default::default() })
        };
        let place = Settings { weather_place: "Oslo".into(), ..state.settings.clone() };
        assert_eq!(asks(&state.handle(Event::Settings(Box::new(place.clone())), 0)), 0);
        let on = Settings { weather: true, ..place.clone() };
        assert_eq!(asks(&state.handle(Event::Settings(Box::new(on)), 0)), 1);
        let count: usize = (0..60).map(|_| asks(&state.handle(clock(), 0))).sum();
        assert_eq!(count, 2, "twice in an hour");
        assert_eq!(asks(&state.handle(Event::Settings(Box::new(place)), 0)), 0);
        let count: usize = (0..60).map(|_| asks(&state.handle(clock(), 0))).sum();
        assert_eq!(count, 0);
        let late = Fact::Weather(Err("late".into()));
        state.handle(Event::Fact(late), 0);
        assert_eq!(state.day.weather, None);
    }

    #[test]
    fn ending_an_app_takes_two_clicks() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(5, "c:\\pin1.exe")]), 0);
        click_app(&mut state, 0, MouseButton::Right);
        assert_eq!(choose(&mut state, "End app"), [Command::Redraw]);
        let commands = choose(&mut state, "End it, unsaved work is lost");
        assert!(commands.contains(&Command::Ask(Request::End(vec![5]))));
        assert!(state.menu.is_none());
    }

    #[test]
    fn saving_energy_means_plain_glass_and_no_movement() {
        let (mut state, _) = start(Mode::Try, false);
        assert!(state.animations());
        let low = crate::quick::Battery { saver: true, ..Default::default() };
        state.handle(Event::Fact(Fact::Battery(Some(low))), 0);
        assert!(!state.animations());
        let off = Settings { saver: false, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(off)), 0);
        assert!(state.animations());
    }

    /// A window in front with its three buttons at the usual place.
    fn with_buttons(state: &mut State, window: isize, maximized: bool) {
        let rect = PixelRect { x: 100, y: 100, width: 900, height: 600 };
        let buttons = PixelRect { x: 830, y: 101, width: 172, height: 38 };
        let can = Can { minimize: true, maximize: true };
        let front = Front { window, rect, buttons, can, maximized, ..Default::default() };
        state.handle(Event::Front(front), 0);
    }

    #[test]
    fn the_round_buttons_act_on_the_window_in_front() {
        let (mut state, _) = start(Mode::Try, false);
        state.handle(Event::Windows(vec![window(1, "c:\\pin1.exe"), window(2, "c:\\new.exe")]), 0);
        with_buttons(&mut state, 2, false);
        assert!(state.titles_on(0).is_none(), "they are off until the user wants them");
        state.settings.title_buttons = true;
        let press = |state: &mut State, button| {
            let place = middle(state.titles_on(0).unwrap().rect_of(button).unwrap());
            assert!(state.view(0).unwrap().input.iter().any(|r| r.contains(place.0, place.1)));
            click_at(state, place, MouseButton::Left)
        };
        use titles::Button::{Close, Minimize, Size};
        let asks = |c: Vec<Command>, request| assert!(c.contains(&Command::Ask(request)), "{c:?}");
        asks(press(&mut state, Minimize), Request::Minimize(2));
        asks(press(&mut state, Size), Request::Maximize(2));
        asks(press(&mut state, Close), Request::Close(vec![2]));
        with_buttons(&mut state, 2, true);
        asks(press(&mut state, Size), Request::Restore(2));
        // Not on the other monitor, not while it moves, not for a program from the
        // list, and not for windows that aren't on the bar.
        assert!(state.titles_on(1).is_none());
        state.front.moving = true;
        assert!(state.titles_on(0).is_none());
        state.front.moving = false;
        state.settings.title_skip = vec!["New.exe".into()];
        assert!(state.titles_on(0).is_none());
        with_buttons(&mut state, 1, false);
        assert!(state.titles_on(0).is_some());
        state.settings.games = vec!["pin1.exe".into()];
        assert!(state.titles_on(0).is_none(), "a game in a window keeps its own");
        with_buttons(&mut state, 77, false);
        assert!(state.titles_on(0).is_none());
    }

    #[test]
    fn the_corner_opens_the_note_and_what_is_written_gets_saved() {
        let (mut state, _) = start(Mode::Try, false);
        state.settings.quick_note = true;
        let (x, y) = (1535.0, 959.0);
        // Only the last few pixels listen, until the pointer is there.
        let listens =
            |state: &State, x, y| state.view(0).unwrap().input.iter().any(|r| r.contains(x, y));
        assert!(listens(&state, x, y) && !listens(&state, x - 30.0, y - 30.0));
        state.handle(Event::Moved { screen: 0, x, y }, 0);
        assert!(listens(&state, x - 30.0, y - 30.0));
        click_at(&mut state, (x - 20.0, y - 20.0), MouseButton::Left);
        assert_eq!(state.open_kind(), Some(Kind::Note));
        let commands = state.handle(Event::Typed("milk".into()), 0);
        assert!(commands.contains(&Command::Tick(true)));
        let commands = state.handle(Event::Second, 0);
        assert!(commands.contains(&Command::SaveNote("milk".into())));
        assert!(commands.contains(&Command::Tick(false)));
        state.handle(Event::Key(Key::Enter), 0);
        // Closing doesn't wait for the next second, and neither does quitting.
        let commands = state.handle(Event::Key(Key::Escape), 0);
        assert!(commands.contains(&Command::SaveNote("milk\n".into())));
        assert_eq!(state.open_kind(), None);
        state.handle(Event::Moved { screen: 0, x, y }, 0);
        click_at(&mut state, (x, y), MouseButton::Left);
        state.handle(Event::Typed("eggs".into()), 0);
        let commands = state.handle(Event::QuitRequested, 0);
        assert_eq!(commands[..2], [Command::SaveNote("milk\neggs".into()), Command::Exit]);
        // A second click in the corner closes it.
        click_at(&mut state, (x - 20.0, y - 20.0), MouseButton::Left);
        assert_eq!(state.open_kind(), None);
        state.settings.quick_note = false;
        assert!(!listens(&state, x, y));
    }

    #[test]
    fn minimized_windows_go_into_their_icon() {
        let (mut state, _) = start(Mode::Try, false);
        let windows = vec![window(1, "c:\\pin1.exe"), window(2, "c:\\new.exe")];
        let commands = state.handle(Event::Windows(windows), 0);
        let places = commands.iter().find_map(|c| match c {
            Command::Places(places) => Some(places.clone()),
            _ => None,
        });
        let places = places.unwrap();
        assert_eq!(places.iter().map(|(w, _)| *w).collect::<Vec<_>>(), [1, 2]);
        let icon = state.place_of(0, Target::App(state.apps.list[0].id)).unwrap();
        assert_eq!(places[0].1.x, to_pixels(icon.x, 120));
        // Told once, until something moves.
        let again = state.handle(Event::Second, 0);
        assert!(!again.iter().any(|c| matches!(c, Command::Places(_))));
        let settings = Settings { to_icon: false, ..state.settings.clone() };
        let commands = state.handle(Event::Settings(Box::new(settings)), 0);
        assert!(commands.contains(&Command::Places(vec![])));
    }

    #[test]
    fn the_menu_of_the_strip_is_about_the_window_in_front() {
        let (mut state, _) = start(Mode::Try, false);
        let settings = Settings { top_strip: true, ..state.settings.clone() };
        let commands = state.handle(Event::Settings(Box::new(settings)), 0);
        assert!(commands.contains(&Command::ReadScreens), "the strip needs room");
        state.handle(Event::Screens(vec![Screen { room: true, ..SCREEN }]), 0);
        state.handle(Event::Windows(vec![window(1, "c:\\pin1.exe"), window(2, "c:\\new.exe")]), 0);
        state.handle(front(2), 0);
        let name = middle(state.place_of(0, Target::Window).unwrap());
        for (row, request) in [
            ("Minimize", Request::Minimize(2)),
            ("Maximize", Request::Maximize(2)),
            ("Close", Request::Close(vec![2])),
        ] {
            click_at(&mut state, name, MouseButton::Left);
            assert!(choose(&mut state, row).contains(&Command::Ask(request)));
        }
        // On the desktop there is no window to close, so it is the bar's menu.
        state.handle(front(0), 0);
        let name = middle(state.place_of(0, Target::Window).unwrap());
        click_at(&mut state, name, MouseButton::Left);
        let rows = &state.menu.as_ref().unwrap().menu.rows;
        assert!(!rows.is_empty());
        assert!(!rows.iter().any(|r| matches!(r, Row::Item(t, _) if t == "Close")));
    }

    #[test]
    fn the_strip_never_lies_on_the_buttons_of_a_window() {
        let (mut state, _) = start(Mode::Full, false);
        let settings = Settings { top_strip: true, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(settings)), 0);
        let has_strip = |state: &State, screen: usize| state.screens[screen].1.strip.is_some();
        assert!(has_strip(&state, 0) && has_strip(&state, 1));

        // As Windows does it: the invisible borders are outside of the monitor.
        let rect = PixelRect { x: -10, y: -10, width: 1940, height: 1160 };
        let large = Front { window: 1, rect, maximized: true, ..Default::default() };
        state.handle(Event::Front(large), 0);
        assert!(!has_strip(&state, 0), "its close button is there");
        assert!(has_strip(&state, 1), "the other monitor has nothing there");
        let clock = state.place_of(0, Target::Clock).unwrap();
        assert!(clock.y > 800.0, "the clock is on the bar, and with it the way to Quit");
        assert!(state.view(0).unwrap().input.iter().all(|r| r.y > 800.0));

        // Half of the screen is not maximized, but its buttons are there too.
        let rect = PixelRect { x: 960, y: 0, width: 960, height: 1100 };
        let half = Front { window: 1, rect, ..Default::default() };
        state.handle(Event::Front(half), 0);
        assert!(!has_strip(&state, 0));
        let rect = PixelRect { x: 100, y: 300, width: 900, height: 600 };
        state.handle(Event::Front(Front { window: 1, rect, ..Default::default() }), 0);
        assert!(has_strip(&state, 0), "nothing is under it any more");
        let desktop = Front { window: 3, rect: SCREEN.whole, desktop: true, ..Default::default() };
        state.handle(Event::Front(desktop), 0);
        assert!(has_strip(&state, 0));

        // With room of its own it stays above a maximized window.
        let screens = vec![Screen { room: true, ..SCREEN }, SECOND];
        state.handle(Event::Screens(screens), 0);
        state.handle(Event::Front(large), 0);
        assert!(has_strip(&state, 0));
    }

    fn place_in_folder(state: &State, app: u64) -> (f32, f32) {
        middle(state.panel_on(0).unwrap().place_of(&Hit::App(app)).unwrap())
    }

    #[test]
    fn a_folder_is_made_filled_and_named_from_the_menu() {
        let (mut state, _) = start(Mode::Try, false);
        let (one, two) = (state.apps.list[0].id, state.apps.list[1].id);
        click_app(&mut state, 0, MouseButton::Right);
        let commands = choose(&mut state, "Move to a new folder");
        assert!(commands.iter().any(|c| matches!(c, Command::SavePins(p) if p[0].is_folder())));
        // Its name can be typed right away, and takes the place of the old one.
        assert!(commands.contains(&Command::Keys(true)));
        state.handle(Event::Typed("Games".into()), 0);
        let commands = state.handle(Event::Key(Key::Enter), 0);
        assert!(commands.contains(&Command::Keys(false)));
        assert!(state.panel.is_none());
        assert_eq!(state.pins[0].name, "Games");
        assert_eq!(state.apps.on_bar().len(), 2);
        // The second app goes there too.
        click_app(&mut state, 1, MouseButton::Right);
        choose(&mut state, "Move to Games");
        assert_eq!(state.apps.on_bar().len(), 1);
        let folder = state.apps.list[0].id;
        assert!(state.apps.in_folder(folder).map(|a| a.id).eq([one, two]));

        // A click shows them, and a click there starts one.
        click_app(&mut state, 0, MouseButton::Left);
        assert_eq!(state.open_kind(), Some(Kind::Folder(folder)));
        assert!(!state.has_keys, "the window in front keeps them");
        let place = place_in_folder(&state, two);
        let commands = click_at(&mut state, place, MouseButton::Left);
        assert!(commands.contains(&Command::Ask(Request::Start {
            app: Some(two),
            target: "c:\\pin2.lnk".into()
        })));
        // The whole folder jumps, because the app has no icon of its own.
        assert!(commands.contains(&Command::Hop(Bar::icon_id(folder))));
        assert!(state.panel.is_none());
        // A second click on the icon closes it again.
        click_app(&mut state, 0, MouseButton::Left);
        click_app(&mut state, 0, MouseButton::Left);
        assert!(state.panel.is_none());

        // The menu of an app in it, and of the folder.
        click_app(&mut state, 0, MouseButton::Left);
        let place = place_in_folder(&state, one);
        click_at(&mut state, place, MouseButton::Right);
        assert!(state.panel.is_none());
        choose(&mut state, "Take out of the folder");
        let names = |state: &State| {
            state.pins.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(names(&state), "Games, Pin 1");
        click_app(&mut state, 0, MouseButton::Right);
        choose(&mut state, "Rename");
        state.handle(Event::Typed("Other".into()), 0);
        state.handle(Event::Key(Key::Escape), 0);
        assert_eq!(names(&state), "Games, Pin 1", "Escape keeps the old name");
        click_app(&mut state, 0, MouseButton::Right);
        choose(&mut state, "Rename");
        state.handle(Event::Typed("Play".into()), 0);
        state.handle(Event::PressedElsewhere, 0);
        assert_eq!(names(&state), "Play, Pin 1");
        click_app(&mut state, 0, MouseButton::Right);
        choose(&mut state, "Take the apps out");
        assert_eq!(names(&state), "Pin 2, Pin 1");
    }

    #[test]
    fn an_open_app_in_a_folder_is_seen_on_the_folder() {
        let (mut state, _) = start(Mode::Try, false);
        let one = state.apps.list[0].id;
        state.act(Action::NewFolder(one), 0);
        state.handle(Event::Key(Key::Enter), 0);
        let mut calling = window(1, "c:\\pin1.exe");
        calling.calling = true;
        state.handle(Event::Windows(vec![calling]), 0);
        state.handle(front(1), 0);
        let folder = state.apps.list[0].clone();
        assert!(folder.is_open() && folder.is_active(1) && folder.is_calling());
        assert_eq!(state.apps.on_bar().len(), 2, "it has no icon of its own");
        // Minimizing goes into the folder.
        let icon = state.place_of(0, Target::App(folder.id)).unwrap();
        assert_eq!(state.places[0].1.x, to_pixels(icon.x, SCREEN.dpi));
        // Win+1 opens the folder.
        state.handle(Event::Number { place: 0, new: false }, 0);
        assert_eq!(state.open_kind(), Some(Kind::Folder(folder.id)));
        // Folders have no icon that could be looked for.
        let asks = state.load_icons(true);
        assert_eq!(asks.len(), 2);
        // The panel closes when the folder goes away.
        state.act(Action::Unfold(folder.id), 0);
        assert!(state.panel.is_none());
    }

    #[test]
    fn a_folder_is_pulled_like_any_other_pin() {
        let (mut state, _) = start(Mode::Try, false);
        let one = state.apps.list[0].id;
        state.act(Action::NewFolder(one), 0);
        state.handle(Event::Key(Key::Enter), 0);
        let folder = state.apps.list[0].id;
        let (x, y) = middle(state.place_of(0, Target::App(folder)).unwrap());
        state.handle(Event::Pressed { screen: 0, x, y, button: MouseButton::Left }, 0);
        state.handle(Event::Moved { screen: 0, x: x + 60.0, y }, 0);
        let button = MouseButton::Left;
        let commands = state.handle(Event::Released { screen: 0, x: x + 60.0, y, button }, 0);
        assert!(commands.iter().any(|c| matches!(c, Command::SavePins(p) if p[1].is_folder())));
        assert!(state.panel.is_none(), "it wasn't a click");
        assert_eq!(state.apps.on_bar()[1].id, folder);
    }

    #[test]
    fn the_wheel_over_an_icon_changes_only_that_app() {
        let (mut state, _) = start(Mode::Try, false);
        let app = state.apps.list[0].id;
        state.handle(Event::Windows(vec![window(1, "c:\\pin1.exe")]), 0);
        let (x, y) = middle(state.place_of(0, Target::App(app)).unwrap());
        state.handle(Event::Moved { screen: 0, x, y }, 0);
        let commands = state.handle(Event::Wheel { screen: 0, x, y, turns: -2.0 }, 0);
        let programs = vec!["c:\\pin1.exe".to_string()];
        let turn = Command::Sound(SoundRequest::Turn { app, programs, by: -0.1 });
        assert!(commands.contains(&turn), "{commands:?}");
        assert!(commands.contains(&Command::Wait(None)), "no preview in the way");
        let volume = Some(Volume { level: 0.6, muted: false });
        state.handle(Event::AppVolume { app, volume }, 0);
        let says = |state: &State, wanted: &str| {
            let nodes = state.view(0).unwrap().frame.nodes;
            nodes.iter().any(|n| matches!(&n.content, Content::Text { text, .. } if text == wanted))
        };
        assert!(says(&state, "60%"));
        // Somewhere else, the answer comes too late.
        state.handle(Event::Moved { screen: 0, x: x + 48.0, y }, 0);
        assert!(!says(&state, "60%"));
        state.handle(Event::AppVolume { app, volume }, 0);
        assert!(!says(&state, "60%"));
        state.handle(Event::Moved { screen: 0, x, y }, 0);
        state.handle(Event::AppVolume { app, volume: None }, 0);
        assert!(says(&state, "Pin 1 has no sound"));

        let settings = Settings { app_volume: false, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(settings)), 0);
        let commands = state.handle(Event::Wheel { screen: 0, x, y, turns: 1.0 }, 0);
        assert!(!commands.iter().any(|c| matches!(c, Command::Sound(_))));
    }

    #[test]
    fn files_are_dropped_on_an_icon_or_wait_for_its_window() {
        let (mut state, _) = start(Mode::Try, false);
        let (one, two) = (state.apps.list[0].id, state.apps.list[1].id);
        state.handle(Event::Windows(vec![window(1, "c:\\pin1.exe")]), 0);
        let place = |state: &State, app| middle(state.place_of(0, Target::App(app)).unwrap());
        let (x, y) = place(&state, two);
        let commands = state.handle(Event::Carried { screen: 0, x, y }, 0);
        assert!(commands.contains(&Command::Catches(true)));
        let files = vec!["c:\\a.txt".to_string()];
        let commands = state.handle(Event::Dropped { screen: 0, x, y, files }, 0);
        let target = Launch { open: "c:\\pin2.exe".into(), args: "\"c:\\a.txt\"".into() };
        assert!(commands.contains(&Command::Ask(Request::Start { app: Some(two), target })));
        assert!(commands.contains(&Command::Catches(false)) && !state.carried);

        // The one that is open comes up after a moment, once.
        let (x, y) = place(&state, one);
        state.handle(Event::Wheel { screen: 0, x, y, turns: 1.0 }, 0);
        let commands = state.handle(Event::Carried { screen: 0, x, y }, 0);
        assert!(commands.iter().any(|c| matches!(c, Command::Wait(Some(_)))));
        let commands = state.handle(Event::Waited, 0);
        assert!(commands.contains(&Command::Ask(Request::Raise(1))));
        assert!(!commands.iter().any(|c| matches!(c, Command::Wait(Some(_)))));
        // Next to the icons, nothing takes files.
        let (x, y) = middle(state.place_of(0, Target::Clock).unwrap());
        let commands = state.handle(Event::Carried { screen: 0, x, y }, 0);
        assert!(commands.contains(&Command::Catches(false)));
        state.handle(Event::CarriedAway, 0);
        assert!(state.pointer.is_none());

        // A folder opens by itself, and the apps in it take files.
        state.act(Action::NewFolder(one), 0);
        state.handle(Event::Key(Key::Enter), 0);
        let folder = state.apps.list[0].id;
        let (x, y) = place(&state, folder);
        let commands = state.handle(Event::Carried { screen: 0, x, y }, 0);
        assert!(!commands.contains(&Command::Catches(true)));
        state.handle(Event::Waited, 0);
        let (x, y) = place_in_folder(&state, one);
        let commands = state.handle(Event::Carried { screen: 0, x, y }, 0);
        assert!(commands.contains(&Command::Catches(true)));
        let files = vec!["c:\\b.txt".to_string()];
        let commands = state.handle(Event::Dropped { screen: 0, x, y, files }, 0);
        assert!(
            commands.iter().any(
                |c| matches!(c, Command::Ask(Request::Start { app: Some(a), .. }) if *a == one)
            )
        );
        assert!(state.panel.is_none());
    }

    #[test]
    fn unread_messages_come_from_titles_and_notifications() {
        let (mut state, _) = start(Mode::Try, false);
        let news = |ids: &[u32]| {
            let one = |id: &u32| crate::day::News {
                id: *id,
                app: "Pin 1".into(),
                open: None,
                title: String::new(),
                text: String::new(),
                time: String::new(),
            };
            Event::Fact(Fact::News(Some(ids.iter().map(one).collect())))
        };
        let unread = |state: &State| state.apps.list[0].unread;
        // What was there before the bar isn't new.
        state.handle(news(&[1, 2]), 0);
        assert_eq!(unread(&state), 0);
        state.handle(news(&[4, 3, 2, 1]), 0);
        assert_eq!(unread(&state), 2);
        // Whoever has the app in front reads them.
        let mut chat = window(1, "c:\\pin1.exe");
        state.handle(Event::Windows(vec![chat.clone()]), 0);
        assert_eq!(unread(&state), 2);
        state.handle(front(1), 0);
        state.handle(front(0), 0);
        assert_eq!(unread(&state), 0);
        state.handle(news(&[5, 4, 3]), 0);
        assert_eq!(unread(&state), 1);
        chat.title = "(7) Pin 1".into();
        state.handle(Event::Windows(vec![chat]), 0);
        assert_eq!(unread(&state), 7);
        let shows = |state: &State| {
            let nodes = state.view(0).unwrap().frame.nodes;
            nodes.iter().any(|n| matches!(&n.content, Content::Text { text, .. } if text == "7"))
        };
        assert!(shows(&state));
        // A folder has the sum.
        state.act(Action::NewFolder(state.apps.list[0].id), 0);
        state.handle(Event::Key(Key::Enter), 0);
        assert!(state.apps.list[0].is_folder() && unread(&state) == 7);
        let settings = Settings { badges: false, ..state.settings.clone() };
        state.handle(Event::Settings(Box::new(settings)), 0);
        assert!(!shows(&state));
    }

    #[test]
    fn widgets_are_gone_during_a_game() {
        let (mut state, _) = start(Mode::Try, false);
        assert!(state.desk().is_none(), "the bar comes first");
        state.handle(front(1), 0);
        assert_eq!(state.desk().map(|(screen, _)| screen), Some(0));
        state.handle(Event::Windows(vec![window(5, "c:\\game.exe")]), 0);
        let front = Front { window: 5, rect: SCREEN.whole, ..Default::default() };
        state.handle(Event::Front(front), 0);
        assert!(state.desk().is_none());
        let clock = ClockText { time: "17:04".into(), ..Default::default() };
        let commands = state.handle(Event::Clock(clock), 0);
        assert!(!commands.iter().any(|c| matches!(c, Command::System(SystemRequest::Zones(_)))));
    }
}
