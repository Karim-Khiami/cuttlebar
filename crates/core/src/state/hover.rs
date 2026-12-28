//! What happens when the pointer rests somewhere, and the panels with windows.

use super::panels::Kind;
use super::{Command, Request, State, area, replace};
use crate::bar::Target;
use crate::keyboard::Key;
use crate::settings::Hiding;
use crate::tiles::{Grid, Step, Switcher, Tile};

/// How long the pointer has to rest, in milliseconds.
const TO_OPEN: u32 = 380;
const TO_CLOSE: u32 = 240;
const TO_HIDE: u32 = 700;
const TO_RAISE: u32 = 600;

/// The widest tile, in the previews and in the list.
const PREVIEW: f32 = 224.0;
const LISTED: f32 = 280.0;
/// How many windows the strip at the side shows.
const STRIP: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) enum Rest {
    #[default]
    Nothing,
    Open(usize, Kind),
    Close,
    /// Brings a window up for what is being carried.
    Raise(u64, isize),
    /// The bar goes below the edge.
    Hide,
}

impl State {
    /// The bar on this monitor may go away: the settings say so, and nobody uses
    /// it.
    fn is_idle(&self, screen: usize) -> bool {
        let hides = match self.settings.auto_hide {
            Hiding::Never => false,
            Hiding::Full => self.has_full_window(screen),
            Hiding::Always => true,
        };
        hides
            && self.pointer.is_none_or(|(on, _)| on != screen)
            && self.panel.as_ref().is_none_or(|p| p.screen != screen)
            && self.menu.as_ref().is_none_or(|m| m.screen != screen)
            && self.pressed.is_none_or(|(on, ..)| on != screen)
            && self.prompt_on(screen).is_none()
    }

    /// The window in front isn't enough for this. A question of a maximized
    /// program is a small window, and a click on another monitor changes nothing
    /// here.
    fn has_full_window(&self, screen: usize) -> bool {
        self.screens.get(screen).is_some_and(|(place, _)| {
            let places = self.windows.iter().filter(|w| !w.minimized).filter_map(|w| w.full);
            places.into_iter().any(|full| place.whole.holds(full))
        })
    }

    /// The bar comes back as soon as someone needs it.
    pub(super) fn come_back(&mut self) -> Vec<Command> {
        let away = std::mem::take(&mut self.away);
        let before = away.len();
        self.away = away.into_iter().filter(|screen| self.is_idle(*screen)).collect();
        super::redraw_if(self.away.len() < before)
    }

    fn rests_on(&self) -> Rest {
        let goes = |screen| self.is_idle(screen) && !self.away.contains(&screen);
        match self.rests_on_bar() {
            Rest::Nothing if (0..self.screens.len()).any(goes) => Rest::Hide,
            rest => rest,
        }
    }

    fn rests_on_bar(&self) -> Rest {
        let open = self.panel.as_ref().map(|p| (p.screen, p.kind));
        let passing = open.is_none_or(|(_, kind)| kind.closes_by_itself());
        if !passing || self.menu.is_some() || self.pressed.is_some() || self.is_on_trial() {
            return Rest::Nothing;
        }
        let over = self.pointer.and_then(|(screen, p)| Some((screen, p.over?)));
        if self.carried {
            return self.rests_with_something(over);
        }
        let wanted = match over {
            Some((screen, Target::App(app))) if self.clicked != Some(app) => {
                let has_windows = self.apps.get(app).is_some_and(|a| !a.windows.is_empty());
                let shows = self.settings.previews && has_windows;
                shows.then_some((screen, Kind::Preview(app)))
            }
            Some((screen, Target::Edge)) => Some((screen, Kind::Strip)),
            _ => None,
        };
        let inside = |(screen, _)| {
            let here = self.pointer.is_some_and(|(on, _)| on == screen);
            let (x, y) = self.pointer_at;
            here && self.panel_on(screen).is_some_and(|c| c.rect.contains(x, y))
        };
        match (wanted, open) {
            (Some(wanted), Some(open)) if wanted == open => Rest::Nothing,
            (Some((screen, kind)), _) => Rest::Open(screen, kind),
            (None, Some(open)) if !inside(open) => Rest::Close,
            _ => Rest::Nothing,
        }
    }

    /// Files can go to a window that is behind others, or to an app in a folder.
    fn rests_with_something(&self, over: Option<(usize, Target)>) -> Rest {
        let Some((screen, Target::App(id))) = over.filter(|_| self.panel.is_none()) else {
            return Rest::Nothing;
        };
        let app = self.apps.get(id).filter(|_| self.clicked != Some(id));
        let window = app.and_then(|a| a.windows.first());
        match (app, window) {
            (Some(app), _) if app.is_folder() => Rest::Open(screen, Kind::Folder(id)),
            (Some(app), Some(window)) if !app.is_active(self.front.window) => {
                Rest::Raise(id, window.handle)
            }
            _ => Rest::Nothing,
        }
    }

    /// Starts or stops the wait when the pointer rests on something else now.
    pub(super) fn watch_rest(&mut self) -> Vec<Command> {
        let rest = self.rests_on();
        if !replace(&mut self.rest, rest) {
            return vec![];
        }
        match rest {
            Rest::Nothing => vec![Command::Wait(None)],
            Rest::Close => vec![Command::Wait(Some(TO_CLOSE))],
            Rest::Hide => vec![Command::Wait(Some(TO_HIDE))],
            Rest::Raise(..) => vec![Command::Wait(Some(TO_RAISE))],
            // From one app to the next there is nothing to wait for.
            Rest::Open(..) if self.panel.is_some() => self.rested(),
            Rest::Open(..) => vec![Command::Wait(Some(TO_OPEN))],
        }
    }

    pub(super) fn rested(&mut self) -> Vec<Command> {
        match std::mem::take(&mut self.rest) {
            Rest::Nothing => vec![],
            Rest::Open(screen, kind) => {
                let mut commands = self.open_panel(screen, kind);
                commands.push(Command::ReadWindows);
                commands
            }
            Rest::Close => self.close_panel(),
            Rest::Raise(app, window) => {
                self.clicked = Some(app);
                vec![Command::Ask(Request::Raise(window))]
            }
            Rest::Hide => {
                self.away = (0..self.screens.len()).filter(|s| self.is_idle(*s)).collect();
                vec![Command::Redraw]
            }
        }
    }

    /// The windows in the panel, and how they are laid out.
    pub(super) fn tiles(&self, screen: usize, kind: Kind) -> (Vec<Tile<'_>>, Grid) {
        let Some((place, bar)) = self.screens.get(screen) else {
            return (vec![], Grid::fit(0, (0.0, 0.0), PREVIEW));
        };
        let area = area(place);
        let width = area.right - area.left;
        match kind {
            Kind::Preview(app) => {
                let app = self.apps.get(app);
                let tile = |window| Tile { window, image: app.and_then(|a| a.image) };
                let tiles: Vec<_> =
                    app.map(|a| a.windows.iter().map(tile).collect()).unwrap_or_default();
                let grid = Grid::fit(tiles.len(), (width - 40.0, bar.top() - 60.0), PREVIEW);
                (tiles, grid)
            }
            Kind::Strip => {
                let mut tiles = Switcher::default().matches(&self.windows, &self.apps.list);
                tiles.retain(|t| t.window.handle != self.front.window);
                tiles.truncate(STRIP);
                // One column.
                let grid = Grid::fit(tiles.len(), (1.0, bar.top() - 40.0), PREVIEW - 24.0);
                (tiles, grid)
            }
            _ => {
                let tiles = self.switcher.matches(&self.windows, &self.apps.list);
                let room = (width * 0.9, area.bottom * 0.8);
                let grid = Grid::fit(tiles.len(), room, LISTED);
                (tiles, grid)
            }
        }
    }

    /// Alt+Tab, or the picture of all windows if nothing is `held`.
    pub(super) fn open_list(&mut self, back: bool, held: bool) -> Vec<Command> {
        if self.open_kind() == Some(Kind::Switcher) {
            return self.list_key(if back { Key::BackTab } else { Key::Tab });
        }
        let front = self.front.rect;
        let (x, y) = (front.x + front.width / 2, front.y + front.height / 2);
        let has_it = |r: crate::layout::PixelRect| {
            (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y)
        };
        let screen = self
            .screens
            .iter()
            .position(|(s, _)| has_it(s.whole))
            .or_else(|| self.screens.iter().position(|(s, _)| s.primary));
        let Some(screen) = screen.filter(|_| !self.windows.is_empty() && self.game.is_none())
        else {
            return vec![Command::ListClosed];
        };
        self.switcher = Switcher::opened(&self.windows, self.front.window, back, held);
        let mut commands = self.open_panel(screen, Kind::Switcher);
        commands.push(Command::ReadWindows);
        commands
    }

    pub(super) fn list_key(&mut self, key: Key) -> Vec<Command> {
        let Some(screen) = self.list_screen() else { return vec![] };
        let (tiles, grid) = self.tiles(screen, Kind::Switcher);
        let shown: Vec<_> = tiles.iter().map(|t| t.window.handle).collect();
        if key == Key::Delete {
            let chosen = self.switcher.chosen(&shown);
            return chosen.map(|w| Command::Ask(Request::Close(vec![w]))).into_iter().collect();
        }
        match self.switcher.key(key, &shown, grid.columns) {
            Step::Stay => vec![Command::Redraw],
            Step::Close => self.close_panel(),
            Step::Choose(window) => self.go_to(window),
        }
    }

    pub(super) fn list_typed(&mut self, text: &str) -> Vec<Command> {
        if self.list_screen().is_none() {
            return vec![];
        }
        self.switcher.typed(text);
        vec![Command::Redraw]
    }

    fn list_screen(&self) -> Option<usize> {
        self.panel.as_ref().filter(|p| p.kind == Kind::Switcher).map(|p| p.screen)
    }

    /// Brings a window to the front and closes the panel.
    pub(super) fn go_to(&mut self, window: isize) -> Vec<Command> {
        let mut commands = Vec::new();
        if self.has_keys {
            commands.push(Command::HandOver(window));
        }
        commands.push(Command::Ask(Request::Focus(window)));
        commands.extend(self.close_panel());
        commands
    }
}
