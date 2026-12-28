//! The panels that grow out of the bar: which one is open, where it is, and
//! what a click or a key in it does.

use std::collections::hash_map::Entry;

use super::{
    Command, Event, OpenMenu, Request, State, area, corner_tile, palette, redraw_if, replace,
};
use crate::apps::{pinned_apps, unpin};
use crate::bar::Target;
use crate::canvas::{Canvas, Hit, Touch};
use crate::field::Field;
use crate::keyboard::Key;
use crate::layout::{DipRect, to_pixels};
use crate::options::Wish;
use crate::panel::{self, Anchor, Menu, Row};
use crate::pill::SoundRequest;
use crate::quick::{Fact, SystemRequest};
use crate::search;
use crate::settings::StartPlace;
use crate::start::Step;
use crate::style::Place;
use crate::tiles::{self, Switcher};
use crate::{folder, note, options, pill, start};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Pill,
    Start,
    /// Quick settings.
    Quick,
    /// The calendar and the notifications.
    Day,
    /// The settings window.
    Options,
    /// What was copied.
    Clips,
    /// A place to write something down.
    Note,
    /// The apps in a folder on the bar.
    Folder(u64),
    /// The same, while its name is being changed.
    Rename(u64),
    /// The windows of an app, above its icon.
    Preview(u64),
    /// The last windows, at the left edge of the screen.
    Strip,
    /// All windows, for Alt+Tab and Win+Tab.
    Switcher,
}

impl Kind {
    /// Opened by a resting pointer, and closed when it goes away.
    pub fn closes_by_itself(self) -> bool {
        matches!(self, Self::Preview(_) | Self::Strip)
    }

    /// A second click there closes it.
    pub fn belongs_to(self, target: Target) -> bool {
        if let (Self::Folder(folder) | Self::Rename(folder), Target::App(app)) = (self, target) {
            return folder == app;
        }
        matches!(
            (self, target),
            (Self::Pill, Target::Pill)
                | (Self::Start, Target::Start)
                | (Self::Quick, Target::Status)
                | (Self::Day, Target::Clock)
                | (Self::Note, Target::Corner)
        )
    }

    /// Letters and keys go to this panel.
    pub fn wants_keys(self) -> bool {
        matches!(
            self,
            Self::Start
                | Self::Switcher
                | Self::Options
                | Self::Clips
                | Self::Note
                | Self::Rename(_)
        )
    }
}

/// Only one is open at a time.
pub(super) struct Panel {
    pub screen: usize,
    pub kind: Kind,
    /// Its middle from left to right. Set once, so the panel stays where it is
    /// when something on the bar grows.
    pub middle: f32,
    pub touch: Touch,
}

impl State {
    /// The open panel, if it is on this monitor.
    pub(super) fn panel_on(&self, screen: usize) -> Option<Canvas<'_>> {
        let open = self.panel.as_ref().filter(|p| p.screen == screen)?;
        let (place, bar) = self.screens.get(screen)?;
        let ((width, height), target) = match open.kind {
            Kind::Pill => (pill::PANEL, Target::Pill),
            Kind::Quick => (self.quick.size(), Target::Status),
            Kind::Day => (self.day.size(self.settings.notifications), Target::Clock),
            Kind::Start => (start::PANEL, Target::Start),
            Kind::Options => (options::PANEL, Target::Empty),
            Kind::Clips => (self.clips.size(), Target::Status),
            Kind::Note => (note::PANEL, Target::Corner),
            Kind::Folder(app) | Kind::Rename(app) => {
                (folder::size(self.apps.in_folder(app).count()), Target::App(app))
            }
            Kind::Preview(app) => (self.tiles(screen, open.kind).1.size(), Target::App(app)),
            Kind::Strip => (self.tiles(screen, open.kind).1.size(), Target::Empty),
            Kind::Switcher => (Switcher::size(self.tiles(screen, open.kind).1), Target::Empty),
        };
        let area = area(place);
        let last = (area.right - width - 8.0).max(area.left + 8.0);
        let x = (open.middle - width / 2.0).clamp(area.left + 8.0, last).round();
        let above = match bar.rect_of(target).filter(|_| bar.is_at_top(target)) {
            Some(r) => r.y + r.height + 8.0,
            None => (bar.top() - 12.0 - height).max(8.0),
        };
        let y = match (open.kind, self.settings.start_place) {
            (Kind::Start, StartPlace::Top) => (area.bottom * 0.14).round().min(above),
            _ => above,
        };
        let y = match open.kind {
            Kind::Options => ((bar.top() - height) / 2.0).max(8.0).round(),
            Kind::Note => corner_tile(&area).y - 8.0 - height,
            Kind::Strip | Kind::Switcher => ((area.bottom - height) / 2.0).round(),
            _ => y,
        };
        let rect = DipRect::new(x, y, width, height);
        let from = match open.kind {
            Kind::Switcher | Kind::Options => rect.centered(width * 0.94, height * 0.94),
            Kind::Strip => DipRect::new(-width, y, width, height),
            Kind::Note => corner_tile(&area),
            _ => bar.rect_of(target).or_else(|| bar.rect_of(Target::Pill))?,
        };
        let touch = open.touch.clone();
        let mut canvas =
            Canvas::new("panel", rect, Some(from), &self.palette, &*self.measure, touch);
        match open.kind {
            Kind::Pill => self.pill.panel(&mut canvas, self.now),
            Kind::Quick => self.quick.panel(&mut canvas, self.pill.volume(), &self.pictures),
            Kind::Day => {
                let news = self.settings.notifications;
                self.day.panel(&mut canvas, &self.clock, &self.pictures, news);
            }
            Kind::Start => self.start.panel(&mut canvas, &self.pins),
            Kind::Options => self.options.panel(&mut canvas, &self.settings),
            Kind::Clips => self.clips.panel(&mut canvas),
            Kind::Note => self.note.panel(&mut canvas),
            Kind::Folder(id) | Kind::Rename(id) => {
                let apps: Vec<_> = self.apps.in_folder(id).collect();
                let (field, front) = (self.naming.as_ref(), self.front.window);
                folder::panel(&mut canvas, self.apps.get(id)?, &apps, field, front, self.loud);
            }
            Kind::Preview(_) | Kind::Strip => {
                let (tiles, grid) = self.tiles(screen, open.kind);
                tiles::show(&mut canvas, grid, &tiles, None, 0.0);
            }
            Kind::Switcher => {
                let (tiles, grid) = self.tiles(screen, open.kind);
                self.switcher.panel(&mut canvas, grid, &tiles);
            }
        }
        Some(canvas)
    }

    pub(super) fn open_kind(&self) -> Option<Kind> {
        self.panel.as_ref().map(|p| p.kind)
    }

    pub(super) fn open_panel(&mut self, screen: usize, kind: Kind) -> Vec<Command> {
        let mut commands = self.close_all();
        match kind {
            Kind::Preview(_) | Kind::Strip | Kind::Switcher | Kind::Folder(_) => {}
            Kind::Rename(folder) => {
                let mut field = Field::default();
                field.typed(self.apps.get(folder).map_or("", |a| &a.name), folder::LONGEST);
                // The first letter takes the place of the old name.
                field.key(Key::SelectAll);
                self.naming = Some(field);
            }
            Kind::Pill => {
                self.pill.opened();
                commands.push(Command::System(SystemRequest::Load));
            }
            Kind::Options => {
                self.options.opened();
                // Someone may have changed the file by hand.
                commands.push(Command::ReadSettings);
            }
            Kind::Clips => self.clips.opened(),
            Kind::Note => self.note.opened(),
            Kind::Quick => {
                self.quick.opened();
                commands.push(Command::System(SystemRequest::Look));
                commands.push(Command::Sound(SoundRequest::WatchApps(true)));
                if self.settings.background_apps {
                    commands.push(Command::System(SystemRequest::Background));
                }
            }
            Kind::Day => {
                self.day.opened();
                if self.settings.notifications {
                    commands.push(Command::System(SystemRequest::News));
                }
            }
            Kind::Start => {
                self.start.opened();
                // An app may have been installed since the last time.
                commands.push(Command::Ask(Request::Apps));
            }
        }
        let Some((place, bar)) = self.screens.get(screen) else { return commands };
        let area = area(place);
        let over = match kind {
            Kind::Pill => bar.rect_of(Target::Pill),
            Kind::Quick | Kind::Clips => bar.rect_of(Target::Status).or(bar.rect_of(Target::Clock)),
            Kind::Day => bar.rect_of(Target::Clock),
            Kind::Preview(app) | Kind::Folder(app) | Kind::Rename(app) => {
                bar.rect_of(Target::App(app))
            }
            Kind::Strip => Some(DipRect::default()),
            Kind::Note => Some(corner_tile(&area)),
            // A bar at a side has its Start there too.
            Kind::Start if self.style.place != Place::Center => bar.rect_of(Target::Start),
            Kind::Start | Kind::Switcher | Kind::Options => None,
        };
        let middle = over.map_or((area.left + area.right) / 2.0, |r| r.x + r.width / 2.0);
        self.panel = Some(Panel { screen, kind, middle, touch: Touch::default() });
        commands.extend(self.redraw());
        commands
    }

    pub(super) fn close_panel(&mut self) -> Vec<Command> {
        let Some(panel) = self.panel.take() else { return vec![] };
        self.menu.take_if(|menu| menu.entry.is_some());
        let mut commands = Vec::new();
        if panel.kind == Kind::Start {
            commands.extend(self.start.closed().into_iter().map(Command::Forget));
        }
        if panel.kind == Kind::Switcher {
            commands.push(Command::ListClosed);
        }
        if panel.kind == Kind::Quick {
            commands.push(Command::Sound(SoundRequest::WatchApps(false)));
        }
        if let (Kind::Rename(folder), Some(name)) = (panel.kind, self.naming.take()) {
            commands.extend(self.rename(folder, name.text().trim()));
        }
        commands.extend(self.save_note());
        commands.push(Command::Redraw);
        commands
    }

    /// Without a new name, the folder keeps the old one.
    fn rename(&mut self, folder: u64, name: &str) -> Vec<Command> {
        let old = self.pin_of(folder).filter(|pin| !name.is_empty() && pin.name != name);
        let Some(pin) = self.pins.iter_mut().find(|pin| old.as_ref() == Some(*pin)) else {
            return vec![];
        };
        pin.name = name.into();
        self.pins_changed()
    }

    pub(super) fn close_all(&mut self) -> Vec<Command> {
        let mut commands = self.close_menu();
        commands.extend(self.close_panel());
        commands
    }

    pub(super) fn has_entry_menu(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.entry.is_some())
    }

    pub(super) fn entry_rows(&self, entry: &search::Entry) -> Vec<Row> {
        panel::entry_menu(entry, pinned_apps(&self.pins).any(|pin| entry.is_same_as(pin)))
    }

    /// The menu for something in Start, with its corner at the pointer.
    pub(super) fn open_entry_menu(&mut self, index: usize, x: f32, y: f32) -> Vec<Command> {
        self.start.select(index);
        let known = |e: &&search::Entry| {
            matches!(e.kind, search::Kind::App | search::Kind::File | search::Kind::Folder)
        };
        let entry = self.start.selected().filter(known).cloned();
        let screen = self.panel.as_ref().map_or(0, |p| p.screen);
        let (Some(entry), Some((place, bar))) = (entry, self.screens.get(screen)) else {
            return vec![Command::Redraw];
        };
        let anchor = Anchor::Corner(y, bar.top() - 4.0);
        let menu = Menu::place(self.entry_rows(&entry), x, anchor, area(place), &*self.measure);
        self.menu = Some(OpenMenu {
            screen,
            menu,
            target: Target::Empty,
            app: None,
            entry: Some(entry),
            middle: x,
            anchor,
            recent: Vec::new(),
            over: None,
            sure: false,
        });
        vec![Command::Redraw]
    }

    /// The keys go to the menu as long as it is open.
    fn menu_key(&mut self, key: Key) -> Vec<Command> {
        let Some(open) = &mut self.menu else { return vec![] };
        match key.plain() {
            Key::Up | Key::BackTab => open.over = open.menu.next(open.over, true),
            Key::Down | Key::Tab => open.over = open.menu.next(open.over, false),
            Key::Enter => {
                let action = open.over.and_then(|row| open.menu.action(row)).cloned();
                let Some(action) = action else { return vec![] };
                let screen = open.screen;
                let mut commands = self.close_menu();
                commands.extend(self.act(action, screen));
                return commands;
            }
            _ => return self.close_menu(),
        }
        vec![Command::Redraw]
    }

    /// The menu key, for the entry that is selected in Start.
    fn open_menu_by_key(&mut self) -> Vec<Command> {
        let Some(index) = self.start.place().filter(|_| self.open_kind() == Some(Kind::Start))
        else {
            return vec![];
        };
        let Some(place) = self.place_in_panel(&Hit::Entry(index)) else { return vec![] };
        let (x, y) = (place.x + place.width / 2.0, place.y + place.height / 2.0);
        let commands = self.open_entry_menu(index, x, y);
        if let Some(open) = &mut self.menu {
            open.over = open.menu.next(None, false);
        }
        commands
    }

    /// Keeps an app of Start on the bar, or removes it from there.
    pub(super) fn pin_entry(&mut self, entry: &search::Entry) -> Vec<Command> {
        if pinned_apps(&self.pins).any(|pin| entry.is_same_as(pin)) {
            unpin(&mut self.pins, |pin| entry.is_same_as(pin));
        } else {
            self.pins.push(entry.to_pin());
        }
        self.pins_changed()
    }

    /// Asks for something that opens a window, and makes room for it.
    pub(super) fn leave_with(&mut self, request: Request) -> Vec<Command> {
        let mut commands = vec![Command::Ask(request)];
        commands.extend(self.close_panel());
        commands
    }

    /// The Windows key, or a click on the Start button.
    pub(super) fn toggle_start(&mut self, screen: Option<usize>) -> Vec<Command> {
        if self.open_kind() == Some(Kind::Start) {
            return self.close_panel();
        }
        match screen {
            Some(screen) if self.is_covered(screen) => vec![],
            Some(screen) => self.open_panel(screen, Kind::Start),
            None => self.open_on_main(Kind::Start),
        }
    }

    /// For keys, which don't say which monitor is meant.
    pub(super) fn open_on_main(&mut self, kind: Kind) -> Vec<Command> {
        // Nothing is shown over a full-screen program, so nothing may open there.
        match self.screens.iter().position(|(s, _)| s.primary) {
            Some(screen) if !self.is_covered(screen) => self.open_panel(screen, kind),
            _ => vec![],
        }
    }

    /// The pointer moved over a panel, or holds something in it.
    pub(super) fn moved_in_panel(&mut self, screen: usize, x: f32, y: f32) -> (bool, Vec<Command>) {
        let canvas = self.panel_on(screen);
        let hit = canvas.as_ref().and_then(|c| c.hit_at(x, y).cloned());
        let held = self.panel.as_ref().and_then(|p| p.touch.held.clone());
        let value = held.as_ref().filter(|h| h.is_slider());
        let value = value.and_then(|h| canvas.as_ref()?.value_at(h, x));
        let mut changed = false;
        let mut commands = Vec::new();
        // After a double click the word stays selected, even if the hand shakes.
        if held.as_ref().is_some_and(Hit::is_text) && self.clicks.0 == 1 {
            self.point_at_text(true);
            changed = true;
        }
        if let (Some(held), Some(value)) = (&held, value) {
            commands = self.pill.slide(held, value);
            commands.extend(self.quick.slide(held, value));
            changed = true;
        }
        if let Some(open) = self.panel.as_mut().filter(|p| p.screen == screen) {
            // Only a pointer that moved chooses, so a panel that opens under it
            // doesn't change what is selected.
            if replace(&mut open.touch.over, hit.clone()) {
                changed = true;
                match hit {
                    Some(Hit::Entry(index)) => self.start.select(index),
                    Some(Hit::Window(window)) => self.switcher.select(window),
                    _ => {}
                }
            }
        }
        (changed, commands)
    }

    /// The button went down on a text.
    pub(super) fn press_text(&mut self, hit: &Hit) -> Vec<Command> {
        // In the settings, this is also what opens the field.
        let opens = matches!(hit, Hit::Field(_));
        let commands = if opens { self.act_in_panel(hit) } else { vec![] };
        self.point_at_text(false);
        let clicks = self.clicks.0;
        if clicks > 1 {
            match self.open_kind() {
                Some(Kind::Start) => self.start.select_text(clicks),
                Some(Kind::Options) => self.options.select_text(clicks),
                Some(Kind::Note) => self.note.select(clicks),
                Some(Kind::Rename(_)) => {
                    self.naming.iter_mut().for_each(|name| name.select(clicks));
                }
                _ => {}
            }
        }
        commands
    }

    /// Puts the caret where the pointer is.
    fn point_at_text(&mut self, select: bool) {
        let screen = self.panel.as_ref().map_or(0, |p| p.screen);
        let Some(rect) = self.panel_on(screen).map(|c| c.rect) else { return };
        let (x, y) = (self.pointer_at.0 - rect.x, self.pointer_at.1 - rect.y);
        let measure = self.measure.clone();
        match self.open_kind() {
            Some(Kind::Start) => self.start.point(x, select, &*measure),
            Some(Kind::Options) => self.options.point(x, select, &*measure),
            Some(Kind::Note) => self.note.point(x, y, select, &*measure),
            Some(Kind::Rename(_)) => {
                let name = self.naming.iter_mut();
                name.for_each(|name| folder::point(name, x, select, &*measure));
            }
            _ => {}
        }
    }

    /// Keeps the caret in view, and tells whether the pointer is over a text.
    pub(super) fn look_after_text(&mut self) -> Option<Command> {
        let measure = self.measure.clone();
        match self.open_kind() {
            Some(Kind::Start) => self.start.follow(&*measure),
            Some(Kind::Options) => self.options.follow(&*measure),
            Some(Kind::Rename(id)) => {
                let count = self.apps.in_folder(id).count();
                self.naming.iter_mut().for_each(|name| folder::follow(name, count, &*measure));
            }
            _ => {}
        }
        let touch = self.panel.as_ref().map(|p| &p.touch);
        let beam =
            touch.and_then(|t| t.held.as_ref().or(t.over.as_ref())).is_some_and(Hit::is_text);
        replace(&mut self.beam, beam).then_some(Command::Beam(beam))
    }

    /// A click on something in the panel.
    pub(super) fn act_in_panel(&mut self, hit: &Hit) -> Vec<Command> {
        match (self.open_kind(), hit) {
            (_, Hit::Window(window)) => self.go_to(*window),
            (_, Hit::CloseWindow(window)) => {
                vec![Command::Ask(Request::Close(vec![*window]))]
            }
            (_, Hit::Setting(page)) => self.leave_for((*page).into()),
            (_, Hit::Setup | Hit::Clips) => {
                let Some(screen) = self.panel.as_ref().map(|p| p.screen) else { return vec![] };
                let kind = if *hit == Hit::Clips { Kind::Clips } else { Kind::Options };
                self.open_panel(screen, kind)
            }
            (_, Hit::SettingsFile) => {
                let mut commands = self.close_panel();
                commands.push(Command::OpenSettings);
                commands
            }
            (_, Hit::Licences) => {
                let mut commands = self.close_panel();
                commands.push(Command::OpenLicences);
                commands
            }
            (Some(Kind::Options), hit) => {
                let typed = self.options.leave_field(hit);
                let mut commands = self.fulfil(typed);
                let wish = self.options.act(hit, &self.settings);
                commands.extend(self.fulfil(wish));
                commands
            }
            (Some(Kind::Clips), Hit::Clip(index)) => {
                let text = self.clips.get(*index).cloned();
                let mut commands: Vec<_> = text.map(Command::Copy).into_iter().collect();
                commands.extend(self.close_panel());
                commands
            }
            (Some(Kind::Clips), Hit::ForgetClip(index)) => {
                self.clips.forget(*index);
                vec![Command::Redraw]
            }
            (Some(Kind::Clips), _) => {
                self.clips.forget_all();
                vec![Command::Redraw]
            }
            (Some(Kind::Note), Hit::Close) => self.close_panel(),
            (Some(Kind::Note), Hit::Clear) => {
                self.note.clear(&*self.measure);
                vec![Command::Redraw]
            }
            (_, Hit::App(app)) => {
                let mut commands = self.close_panel();
                commands.extend(self.click(*app, None));
                commands
            }
            (Some(Kind::Folder(folder)), Hit::Text) => {
                let screen = self.panel.as_ref().map_or(0, |p| p.screen);
                self.open_panel(screen, Kind::Rename(folder))
            }
            (Some(Kind::Rename(_)), _) => vec![],
            // The caret went there when the button went down.
            (Some(Kind::Note | Kind::Start), Hit::Text) => vec![],
            (Some(Kind::Note), _) => vec![],
            (Some(Kind::Quick), Hit::Program(index)) => {
                let program = self.quick.program(*index).map(|p| p.open.clone());
                program.map(|open| self.leave_for(open)).unwrap_or_default()
            }
            (Some(Kind::Quick), Hit::NextTheme) => {
                self.change("theme", self.settings.theme.next().key().into())
            }
            (Some(Kind::Quick), hit) if *hit != Hit::Mute => self.quick.act(hit),
            (Some(Kind::Day), Hit::News(id)) => {
                let Some(open) = self.day.get(*id).map(|n| n.open.clone()) else {
                    return vec![];
                };
                let mut commands = self.day.act(&Hit::Dismiss(*id));
                commands.extend(open.map(|o| self.leave_for(o)).unwrap_or_default());
                commands
            }
            (Some(Kind::Day), hit) => self.day.act(hit),
            (Some(Kind::Start), Hit::Pin) => {
                let Some(entry) = self.start.selected().cloned() else { return vec![] };
                self.pin_entry(&entry)
            }
            (Some(Kind::Start), Hit::Show) => {
                let Some(file) = self.start.selected().map(|e| e.open.clone()) else {
                    return vec![];
                };
                self.leave_with(Request::Show(file))
            }
            (Some(Kind::Start), hit) => {
                let step = self.start.act(hit);
                self.step(step)
            }
            _ => self.pill.act(hit, self.now),
        }
    }

    fn fulfil(&mut self, wish: Wish) -> Vec<Command> {
        match wish {
            Wish::Stay => vec![Command::Redraw],
            Wish::Close => self.close_panel(),
            Wish::Change(key, value) => {
                let mut commands = self.change(key, value);
                commands.push(Command::Redraw);
                commands
            }
        }
    }

    /// Opens something and closes the panel.
    fn leave_for(&mut self, target: String) -> Vec<Command> {
        self.leave_with(Request::Start { app: None, target: target.into() })
    }

    pub(super) fn learn(&mut self, fact: Fact) -> Vec<Command> {
        match fact {
            Fact::News(news) => {
                if let Some(news) = news.as_ref().filter(|_| !self.knows_news) {
                    self.read.extend(news.iter().map(|n| n.id));
                    self.knows_news = true;
                }
                let open = self.open_kind() == Some(Kind::Day);
                self.day.set_news(news.filter(|_| self.settings.notifications), open);
            }
            Fact::Load(load) => self.pill.set_load(load),
            Fact::Zones(times) => {
                self.desk.set(times);
                // The sun may have risen.
                self.palette = palette(&self.settings, self.shown_look());
            }
            Fact::Weather(weather) => {
                // An answer can come after the weather was switched off.
                if self.settings.weather_wish().is_some() {
                    self.day.weather = Some(weather);
                }
            }
            fact => {
                self.quick.learn(fact);
                self.palette = palette(&self.settings, self.shown_look());
            }
        }
        self.redraw()
    }

    pub(super) fn step(&mut self, step: Step) -> Vec<Command> {
        match step {
            Step::Stay => vec![Command::Redraw],
            Step::Close => self.close_panel(),
            Step::Open(entry) => {
                let mut commands = self.open_entry(&entry);
                commands.extend(self.close_panel());
                commands
            }
            Step::Admin(entry) => {
                let mut commands = vec![Command::Ask(Request::Elevate(entry.open.clone().into()))];
                commands.extend(self.count_entry(entry.open, true));
                commands.extend(self.close_panel());
                commands
            }
            Step::Do(session) => {
                let mut commands = self.close_panel();
                commands.push(Command::Session(session));
                commands
            }
        }
    }

    fn open_entry(&mut self, entry: &search::Entry) -> Vec<Command> {
        let request = Request::Start { app: None, target: entry.open.clone().into() };
        match entry.kind {
            search::Kind::Answer => return vec![Command::Copy(entry.open.clone())],
            search::Kind::Timer(seconds) => {
                self.pill.start_timer(seconds, self.now);
                return vec![];
            }
            search::Kind::Theme(theme) => return self.change("theme", theme.key().into()),
            search::Kind::Style(style) => return self.change("style", style.key().into()),
            // What somebody looks for isn't kept.
            search::Kind::Web => return vec![Command::Ask(request)],
            _ => {}
        }
        let mut commands = vec![Command::Ask(request)];
        commands.extend(self.count_entry(entry.open.clone(), true));
        commands
    }

    pub(super) fn typed(&mut self, text: &str) -> Vec<Command> {
        if self.has_entry_menu() {
            self.menu = None;
        }
        if self.open_kind() == Some(Kind::Switcher) {
            return self.list_typed(text);
        }
        match self.open_kind() {
            Some(Kind::Start) => {
                let step = self.start.typed(text);
                self.step(step)
            }
            Some(Kind::Options) => {
                let wish = self.options.typed(text);
                self.fulfil(wish)
            }
            Some(Kind::Note) => {
                self.note.typed(text, &*self.measure);
                vec![Command::Redraw]
            }
            Some(Kind::Rename(_)) => {
                let longest = folder::LONGEST;
                redraw_if(self.naming.as_mut().is_some_and(|name| name.typed(text, longest)))
            }
            _ => vec![],
        }
    }

    pub(super) fn key(&mut self, key: Key) -> Vec<Command> {
        if self.open_kind() == Some(Kind::Switcher) {
            return self.list_key(key);
        }
        if self.has_entry_menu() {
            return self.menu_key(key);
        }
        if key == Key::Menu {
            return self.open_menu_by_key();
        }
        if matches!(key, Key::Copy | Key::Cut) {
            let text = match self.open_kind() {
                Some(Kind::Start) => self.start.selected_text(),
                Some(Kind::Options) => self.options.selected_text(),
                Some(Kind::Note) => self.note.selected_text(),
                Some(Kind::Rename(_)) => self.naming.as_ref().and_then(Field::selection),
                _ => None,
            };
            let mut commands: Vec<_> = text.map(|t| Command::Copy(t.into())).into_iter().collect();
            if key == Key::Cut && !commands.is_empty() {
                commands.extend(self.key(Key::Delete));
            }
            return commands;
        }
        match self.open_kind() {
            Some(Kind::Start) => {
                let step = self.start.key(key);
                self.step(step)
            }
            Some(Kind::Options) => {
                let wish = self.options.key(key);
                self.fulfil(wish)
            }
            Some(Kind::Clips | Kind::Note) if key == Key::Escape => self.close_panel(),
            Some(Kind::Rename(_)) => match key.plain() {
                Key::Enter => self.close_panel(),
                Key::Escape => {
                    // The folder keeps its name.
                    self.naming = None;
                    self.close_panel()
                }
                _ => redraw_if(self.naming.as_mut().is_some_and(|name| name.key(key).is_some())),
            },
            Some(Kind::Note) => redraw_if(self.note.key(key, &*self.measure)),
            _ => vec![],
        }
    }

    /// Turns of the wheel, positive away from the user.
    pub(super) fn wheel(&mut self, screen: usize, x: f32, y: f32, turns: f32) -> Vec<Command> {
        if self.has_entry_menu() {
            return self.close_menu();
        }
        if self.panel_on(screen).is_some_and(|c| c.rect.contains(x, y)) {
            let rows = turns.signum() as i32 * (turns.abs().round() as i32).max(1);
            let moved = match self.open_kind() {
                Some(Kind::Start) => self.start.scroll(rows),
                Some(Kind::Quick) => self.quick.scroll(rows),
                Some(Kind::Day) => self.day.scroll(rows),
                Some(Kind::Options) => self.options.scroll(rows),
                Some(Kind::Clips) => self.clips.scroll(rows),
                Some(Kind::Note) => self.note.scroll(rows),
                Some(Kind::Folder(_)) => {
                    let over = self.panel.as_ref().and_then(|p| p.touch.over.clone());
                    let Some(Hit::App(app)) = over else { return vec![] };
                    return self.turn_app(app, turns);
                }
                _ => false,
            };
            return redraw_if(moved);
        }
        match self.target_at(screen, x, y) {
            Some(Target::Pill) => {
                let mut commands = self.pill.turn(turns);
                commands.extend(self.redraw());
                commands
            }
            Some(Target::App(app)) => {
                let commands = self.turn_app(app, turns);
                if commands.is_empty() {
                    return commands;
                }
                // The windows of the app would cover its volume.
                self.clicked = Some(app);
                let shows = matches!(self.open_kind(), Some(Kind::Preview(_)));
                let closed = if shows { self.close_panel() } else { vec![] };
                closed.into_iter().chain(commands).collect()
            }
            _ => vec![],
        }
    }

    /// Makes one app louder or quieter, five percent per notch.
    fn turn_app(&mut self, app: u64, turns: f32) -> Vec<Command> {
        let found = self.apps.get(app).filter(|a| self.settings.app_volume && !a.is_folder());
        let Some(found) = found else { return vec![] };
        let programs = found.programs();
        vec![Command::Sound(SoundRequest::Turn { app, programs, by: turns * 0.05 })]
    }

    /// Everything that the open panel still needs from outside.
    pub(super) fn panel_needs(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        let keys = self.open_kind().is_some_and(Kind::wants_keys);
        if replace(&mut self.has_keys, keys) {
            commands.push(Command::Keys(keys));
        }
        let wanted = match self.open_kind() {
            Some(Kind::Quick) => self.quick.wants(),
            Some(Kind::Day) => self.day.wants(),
            _ => vec![],
        };
        let size = to_pixels(30.0, self.finest_dpi()) as u32;
        for open in wanted {
            if let Entry::Vacant(place) = self.pictures.entry(open) {
                let open = place.key().clone();
                place.insert(None);
                commands.push(Command::Ask(Request::Picture { open, big: false, size }));
            }
        }
        if self.open_kind() != Some(Kind::Start) {
            self.sought = None;
            return commands;
        }
        commands
            .extend(self.start.missing_pictures(self.finest_dpi()).into_iter().map(Command::Ask));
        let text = self.start.looks_for().filter(|_| self.settings.find_files);
        if replace(&mut self.sought, text.clone())
            && let Some(text) = text
        {
            commands.push(Command::Ask(Request::Find(text)));
        }
        commands
    }

    pub(super) fn start_event(&mut self, event: Event) -> Vec<Command> {
        match event {
            Event::Apps(apps) => {
                self.start.set_apps(apps);
                let mut commands = self.count_what_is_open();
                if self.open_kind() == Some(Kind::Start) {
                    commands.push(Command::Redraw);
                }
                return commands;
            }
            Event::Found { text, files } => self.start.set_files(&text, files),
            Event::Pictured { open, big: true, picture: None } => {
                self.start.skipped(&open);
                return vec![];
            }
            Event::Pictured { open, big, picture: Some(picture) } => {
                let id = self.new_image();
                // A panel and Start can wait for the same one. Both have asked.
                let replaces = match self.pictures.get_mut(&open) {
                    Some(empty @ None) if !big => {
                        *empty = Some(id);
                        None
                    }
                    _ => self.start.set_picture(open, big, id),
                };
                return vec![Command::Image { id, picture, replaces }, Command::Redraw];
            }
            _ => return vec![],
        }
        if self.open_kind() == Some(Kind::Start) { vec![Command::Redraw] } else { vec![] }
    }
}
