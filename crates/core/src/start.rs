//! Start: the apps that are used most, all apps in a grid, and a list of matches
//! as soon as something is typed. A panel like the pill's, but it also takes the
//! keyboard.

use std::collections::HashMap;

use crate::apps::Pin;
use crate::canvas::{Canvas, Hit};
use crate::field::Field;
use crate::frame::{Align, ImageId, Measure};
use crate::glyph::Glyph;
use crate::keyboard::{Go, Key};
use crate::layout::{DipRect, to_pixels};
use crate::search::{Entry, Kind, Session, Usage, find};
use crate::state::Request;
use crate::web::Engine;

/// Width and height of the panel.
pub const PANEL: (f32, f32) = (680.0, 542.0);
const EDGE: f32 = 20.0;
const TOP: f32 = 74.0;
const COLUMNS: usize = 6;
/// Both parts together. The apps that are used most fill one of them.
const ROWS: usize = 4;
/// The words above each part.
const HEAD: f32 = 24.0;
const CELL: (f32, f32) = ((PANEL.0 - 2.0 * EDGE) / COLUMNS as f32, 90.0);
/// Rows of the list with matches.
const LINES: usize = 9;
const LINE: f32 = 45.0;
const LIST: f32 = 392.0;
/// Icons are loaded in this size.
pub const ICON: f32 = 44.0;
pub const PREVIEW: f32 = 150.0;
const LONGEST: usize = 80;
/// Where the typed text is, and its size.
const TEXT: f32 = EDGE + 44.0;
const ROOM: f32 = PANEL.0 - 2.0 * EDGE - 90.0;
const SIZE: f32 = 15.0;

/// What a key or a click means for the rest of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Only the panel changed.
    Stay,
    Close,
    Open(Entry),
    /// Opens it as administrator. Windows asks first.
    Admin(Entry),
    Do(Session),
}

#[derive(Default)]
pub struct Start {
    query: Field,
    /// All apps in the order of the alphabet.
    apps: Vec<Entry>,
    /// Files for the text that `Request::Find` was asked with.
    files: Vec<Entry>,
    pub usage: Usage,
    /// Where the web is searched, if at all.
    pub engine: Engine,
    /// Whether the apps that are used most have their own row.
    pub most_used: bool,
    /// What is shown: the whole grid, or the matches.
    list: Vec<Entry>,
    /// So many at the start of the list are the ones that are used most. Each of
    /// them comes again among all apps.
    often: usize,
    selected: usize,
    /// The first visible row.
    top: usize,
    /// The chips with lock, restart and so on.
    power: bool,
    /// Waits for a yes.
    asks: Option<Session>,
    /// By what an entry opens. `None` while somebody looks for the picture.
    pictures: HashMap<(String, bool), Option<ImageId>>,
}

impl Start {
    pub fn new(usage: Usage) -> Self {
        Self { usage, ..Default::default() }
    }

    pub fn set_apps(&mut self, mut apps: Vec<Entry>) {
        apps.sort_by_cached_key(|a| a.name.to_lowercase());
        apps.dedup_by(|a, b| a.open == b.open);
        if apps != self.apps {
            self.apps = apps;
            self.refresh();
        }
    }

    /// Starts with an empty field each time.
    pub fn opened(&mut self) {
        self.clear();
        (self.power, self.asks) = (false, None);
    }

    /// Pictures of files aren't kept. The apps' icons are.
    pub fn closed(&mut self) -> Vec<ImageId> {
        let kept = |key: &(String, bool)| !key.1 && self.apps.iter().any(|a| a.open == key.0);
        let gone: Vec<_> = self.pictures.keys().filter(|k| !kept(k)).cloned().collect();
        gone.iter().filter_map(|key| self.pictures.remove(key).flatten()).collect()
    }

    fn is_grid(&self) -> bool {
        self.query.text().trim().is_empty()
    }

    fn clear(&mut self) {
        self.query.clear();
        self.files.clear();
        self.refresh();
        (self.selected, self.top) = (0, 0);
    }

    /// The apps that are opened most, and at most one row of them.
    fn used_most(&self) -> Vec<Entry> {
        let mut often: Vec<_> =
            self.apps.iter().filter(|a| self.usage.count(&a.open) > 0).collect();
        often.sort_by_key(|a| std::cmp::Reverse(self.usage.count(&a.open)));
        often.into_iter().take(COLUMNS).cloned().collect()
    }

    fn refresh(&mut self) {
        let before = self.entry().map(|e| (self.selected < self.often, e.open.clone()));
        self.often = 0;
        self.list = if self.is_grid() {
            let mut list = if self.most_used { self.used_most() } else { vec![] };
            self.often = list.len();
            list.extend(self.apps.iter().cloned());
            list
        } else {
            find(self.query.text(), &self.apps, &self.files, &self.usage, self.engine)
        };
        // Files arrive late. What the user has selected stays selected.
        let place = before.and_then(|(often, open)| {
            let from = if often { 0 } else { self.often };
            self.list[from..].iter().position(|e| e.open == open).map(|place| from + place)
        });
        let moved = self.selected > 0;
        self.selected = place.filter(|_| moved).unwrap_or(0);
        self.keep_in_sight();
    }

    fn text_changed(&mut self) -> Step {
        (self.selected, self.top, self.asks) = (0, 0, None);
        // Files for the old text may still fit. The new ones replace them soon.
        if self.is_grid() {
            self.files.clear();
        }
        self.refresh();
        Step::Stay
    }

    /// The text to look for in files.
    pub fn looks_for(&self) -> Option<String> {
        let text = self.query.text().trim();
        (text.chars().count() >= 2).then(|| text.to_lowercase())
    }

    pub fn set_files(&mut self, text: &str, files: Vec<Entry>) {
        if self.looks_for().as_deref() == Some(text) {
            self.files = files;
            self.refresh();
        }
    }

    pub fn typed(&mut self, text: &str) -> Step {
        // A space at the start would only hide the grid.
        let text = if self.query.is_empty() { text.trim_start() } else { text };
        if self.query.typed(text, LONGEST) { self.text_changed() } else { Step::Stay }
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.query.selection()
    }

    /// The pointer is on the text. `x` is measured from the panel's left edge.
    pub fn point(&mut self, x: f32, select: bool, measure: &dyn Measure) {
        self.query.point(x - TEXT, select, SIZE, measure);
    }

    pub fn select_text(&mut self, clicks: u32) {
        self.query.select(clicks);
    }

    /// After every change of the text or the caret.
    pub fn follow(&mut self, measure: &dyn Measure) {
        self.query.follow(ROOM, SIZE, measure);
    }

    fn entry(&self) -> Option<&Entry> {
        self.list.get(self.selected)
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entry()
    }

    /// The place of the selected entry in the list.
    pub fn place(&self) -> Option<usize> {
        self.entry().map(|_| self.selected)
    }

    pub fn select(&mut self, index: usize) {
        if index < self.list.len() && self.selected != index {
            self.selected = index;
            self.asks = None;
        }
    }

    pub fn key(&mut self, key: Key) -> Step {
        if let Some(session) = self.asks {
            return match key {
                Key::Enter => Step::Do(session),
                _ => {
                    self.asks = None;
                    Step::Stay
                }
            };
        }
        // As long as there is text, the arrows to the side belong to it. Up and
        // down go through the list.
        let key = match key {
            Key::Caret(Go::Up | Go::Down, _) => key.plain(),
            _ if self.query.is_empty() => key.plain(),
            _ => key,
        };
        if !self.query.is_empty()
            && let Some(changed) = self.query.key(key)
        {
            return if changed { self.text_changed() } else { Step::Stay };
        }
        let (across, often) = (self.across(), self.often);
        let page = across * (self.rows() - 1);
        let last = self.list.len().saturating_sub(1);
        // `None` is the row with the apps that are used most.
        let inside = self.selected.checked_sub(often);
        let place = match (key, inside) {
            (Key::Up, Some(i)) if i >= across => Some(self.selected - across),
            (Key::Up, Some(i)) if often > 0 => Some(i.min(often - 1)),
            (Key::Up, _) => Some(self.selected),
            (Key::Down, Some(_)) => Some(self.selected + across),
            (Key::Down, None) => Some(often + self.selected),
            (Key::Left | Key::BackTab, _) => Some(self.selected.saturating_sub(1)),
            (Key::Right | Key::Tab, _) => Some(self.selected + 1),
            (Key::Home, _) => {
                self.top = 0;
                Some(0)
            }
            (Key::End, _) => Some(last),
            (Key::PageUp, Some(i)) if i > 0 => Some(often + i.saturating_sub(page)),
            (Key::PageUp, _) => Some(0),
            (Key::PageDown, Some(_)) => Some(self.selected + page),
            (Key::PageDown, None) => Some(often),
            _ => None,
        };
        if let Some(place) = place {
            self.selected = place.min(last);
            self.keep_in_sight();
            return Step::Stay;
        }
        match key {
            Key::Enter => self.open(),
            Key::AdminEnter => self.open_as_admin(),
            Key::Escape if self.query.is_empty() => Step::Close,
            Key::Escape => {
                self.clear();
                Step::Stay
            }
            _ => Step::Stay,
        }
    }

    /// Opens the selected entry. Restarting and the like asks first.
    fn open(&mut self) -> Step {
        match self.entry() {
            Some(Entry { kind: Kind::Session(session), .. }) => self.session(*session),
            Some(entry) => Step::Open(entry.clone()),
            None => Step::Stay,
        }
    }

    /// What Windows can't start that way opens as usual.
    fn open_as_admin(&mut self) -> Step {
        match self.entry() {
            Some(entry) if entry.admin => Step::Admin(entry.clone()),
            _ => self.open(),
        }
    }

    fn session(&mut self, session: Session) -> Step {
        if session.closes_everything() {
            self.asks = Some(session);
            return Step::Stay;
        }
        Step::Do(session)
    }

    pub fn act(&mut self, hit: &Hit) -> Step {
        match hit {
            Hit::Entry(index) => {
                self.select(*index);
                self.open()
            }
            Hit::Open => self.open(),
            Hit::Admin => self.open_as_admin(),
            Hit::Clear => {
                self.clear();
                Step::Stay
            }
            Hit::Power => {
                self.power = !self.power;
                Step::Stay
            }
            Hit::Session(session) => self.session(*session),
            Hit::Yes => self.asks.map_or(Step::Stay, Step::Do),
            Hit::No => {
                self.asks = None;
                Step::Stay
            }
            _ => Step::Stay,
        }
    }

    /// The app of an icon on the bar, if Start knows it.
    pub fn entry_of(&self, pin: &Pin) -> Option<&Entry> {
        let own = self.apps.iter().find(|entry| entry.is_same_as(pin));
        own.or_else(|| self.apps.iter().find(|entry| entry.is_browser_of(pin)))
    }

    pub fn has_apps(&self) -> bool {
        !self.apps.is_empty()
    }

    fn across(&self) -> usize {
        if self.is_grid() { COLUMNS } else { 1 }
    }

    /// Rows that scroll. The ones that are used most stay where they are.
    fn rows(&self) -> usize {
        match (self.is_grid(), self.often) {
            (true, 0) => ROWS,
            (true, _) => ROWS - 1,
            (false, _) => LINES,
        }
    }

    /// Rows that can be scrolled past.
    fn most_top(&self) -> usize {
        (self.list.len() - self.often).div_ceil(self.across()).saturating_sub(self.rows())
    }

    fn keep_in_sight(&mut self) {
        if let Some(inside) = self.selected.checked_sub(self.often) {
            let row = inside / self.across();
            let first = (row + 1).saturating_sub(self.rows());
            self.top = self.top.clamp(first, row);
        }
        self.top = self.top.min(self.most_top());
    }

    /// Positive is up, like Windows counts the wheel.
    pub fn scroll(&mut self, rows: i32) -> bool {
        let top = self.top as i32 - rows;
        let top = top.clamp(0, self.most_top() as i32) as usize;
        std::mem::replace(&mut self.top, top) != top
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let across = self.across();
        let from = self.often + self.top * across;
        let all = self.list.iter().enumerate();
        all.clone().take(self.often).chain(all.skip(from).take(self.rows() * across))
    }

    /// Pictures that are about to be shown and that nobody looks for yet.
    pub fn missing_pictures(&mut self, dpi: u32) -> Vec<Request> {
        let has_picture = |e: &Entry| matches!(e.kind, Kind::App | Kind::File | Kind::Folder);
        let mut wanted: Vec<_> = self
            .visible()
            .filter(|(_, e)| has_picture(e))
            .map(|(_, e)| (e.open.clone(), false))
            .collect();
        if !self.is_grid()
            && let Some(entry) = self.entry().filter(|e| has_picture(e))
        {
            wanted.push((entry.open.clone(), true));
        }
        wanted.retain(|key| !self.pictures.contains_key(key));
        let ask = |(open, big): (String, bool)| {
            self.pictures.insert((open.clone(), big), None);
            let size = if big { PREVIEW } else { ICON };
            Request::Picture { open, big, size: to_pixels(size, dpi) as u32 }
        };
        wanted.into_iter().map(ask).collect()
    }

    /// A large picture was skipped, because another one was wanted meanwhile.
    pub fn skipped(&mut self, open: &str) {
        let selected = self.entry().is_some_and(|e| e.open == open);
        // For a file without any picture, asking again wouldn't help.
        if !selected {
            self.pictures.remove(&(open.to_string(), true));
        }
    }

    /// Returns the picture that this one replaces.
    pub fn set_picture(&mut self, open: String, big: bool, image: ImageId) -> Option<ImageId> {
        self.pictures.insert((open, big), Some(image)).flatten()
    }

    fn picture(&self, entry: &Entry, big: bool) -> Option<ImageId> {
        self.pictures.get(&(entry.open.clone(), big)).copied().flatten()
    }

    pub fn panel(&self, canvas: &mut Canvas, pins: &[Pin]) {
        self.field(canvas);
        if self.is_grid() {
            self.grid(canvas);
        } else {
            self.matches(canvas);
        }
        self.scroll_bar(canvas);
        self.footer(canvas, pins);
    }

    fn field(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        let field = canvas.at(EDGE, 18.0, PANEL.0 - 2.0 * EDGE, 42.0);
        canvas.fill("field", field, 21.0, palette.lift);
        canvas.hit(field, Hit::Text);
        let sign = canvas.at(EDGE + 13.0, 29.0, 20.0, 20.0);
        canvas.glyph("magnifier", sign, Glyph::Search, palette.muted);
        let place = canvas.at(TEXT, 18.0, ROOM, 41.0);
        self.query.show(canvas, "query", place, SIZE, "Search apps, files and settings", true);
        if !self.query.is_empty() {
            let clear = canvas.at(PANEL.0 - EDGE - 38.0, 22.0, 34.0, 34.0);
            canvas.button(Hit::Clear, clear, Glyph::Cross, true);
        }
    }

    /// `part` keeps the icon in the list apart from the large one. Two parts
    /// with the same id would be one thing at two places.
    fn icon(&self, canvas: &mut Canvas, part: &str, entry: &Entry, place: DipRect) {
        let palette = canvas.palette;
        let id = (part, &entry.open);
        let glyph = match entry.kind {
            Kind::Answer => Glyph::Equals,
            Kind::Timer(_) => Glyph::Timer,
            Kind::Theme(_) => Glyph::Drop,
            Kind::Style(_) => Glyph::Wave,
            Kind::Web => Glyph::Globe,
            Kind::Setting => Glyph::Gear,
            Kind::Session(session) => sign(session),
            Kind::App | Kind::Folder | Kind::File => {
                match self.picture(entry, false) {
                    Some(image) => canvas.cover(id, place, image, 0.0),
                    None => {
                        let empty = place.centered(place.width * 0.8, place.height * 0.8);
                        canvas.fill(("empty", id), empty, place.width * 0.2, palette.lift);
                    }
                }
                return;
            }
        };
        canvas.fill(("tile", id), place, place.width * 0.28, palette.lift);
        let inner = place.centered(place.width * 0.62, place.height * 0.62);
        canvas.glyph(id, inner, glyph, palette.text);
    }

    /// Where the rows with all apps begin.
    fn below(&self) -> f32 {
        TOP + HEAD + if self.often > 0 { CELL.1 + HEAD } else { 0.0 }
    }

    fn grid(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        if self.list.is_empty() {
            let place = canvas.at(EDGE, TOP, PANEL.0 - 2.0 * EDGE, 60.0);
            let text = "Reading your apps…";
            canvas.text("reading", place, text, 14.0, false, Align::Center, palette.muted);
        }
        let mut head = |id: &str, y: f32, text: &str| {
            let place = canvas.at(EDGE + 10.0, y, PANEL.0 - 2.0 * EDGE - 20.0, HEAD);
            canvas.text(id, place, text, 12.0, true, Align::Left, palette.muted);
        };
        if self.often > 0 {
            head("most used", TOP, "Most used");
        }
        if !self.list.is_empty() {
            head("all apps", self.below() - HEAD, "All apps");
        }
        for (index, entry) in self.visible() {
            let often = index < self.often;
            let (column, y) = match index.checked_sub(self.often) {
                None => (index, TOP + HEAD),
                Some(i) => {
                    let row = i / COLUMNS - self.top;
                    (i % COLUMNS, self.below() + row as f32 * CELL.1)
                }
            };
            let x = EDGE + column as f32 * CELL.0;
            let cell = canvas.at(x, y, CELL.0, CELL.1);
            if index == self.selected {
                let tile = cell.centered(CELL.0 - 6.0, CELL.1 - 4.0);
                canvas.fill("selected", tile, 16.0, palette.lift);
            }
            let icon = canvas.at(x + (CELL.0 - ICON) / 2.0, y + 10.0, ICON, ICON);
            self.icon(canvas, if often { "often icon" } else { "icon" }, entry, icon);
            let name = canvas.at(x + 8.0, y + 59.0, CELL.0 - 16.0, 20.0);
            let id = (if often { "often name" } else { "name" }, &entry.open);
            canvas.text(id, name, &entry.name, 12.0, false, Align::Center, palette.text);
            canvas.hit(cell, Hit::Entry(index));
        }
    }

    fn matches(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        if self.list.is_empty() {
            let place = canvas.at(EDGE, TOP + 130.0, PANEL.0 - 2.0 * EDGE, 60.0);
            let text = "Nothing found";
            canvas.text("nothing", place, text, 15.0, false, Align::Center, palette.muted);
            return;
        }
        for (index, entry) in self.visible() {
            let y = TOP + (index - self.top) as f32 * LINE;
            let line = canvas.at(EDGE, y, LIST, LINE);
            if index == self.selected {
                canvas.fill("selected", line.centered(LIST, LINE - 3.0), 14.0, palette.lift);
            }
            let icon = canvas.at(EDGE + 10.0, y + (LINE - 28.0) / 2.0, 28.0, 28.0);
            self.icon(canvas, "icon", entry, icon);
            let kind = kind_name(entry.kind);
            let small = canvas.measure.width(kind, 11.5, false) + 4.0;
            let wide = LIST - 50.0 - small - 22.0;
            let name = canvas.at(EDGE + 50.0, y, wide, LINE - 1.0);
            let id = ("name", &entry.open);
            canvas.text(id, name, &entry.name, 14.0, index == 0, Align::Left, palette.text);
            let place = canvas.at(EDGE + LIST - small - 12.0, y, small, LINE - 1.0);
            let id = ("kind", &entry.open);
            canvas.text(id, place, kind, 11.5, false, Align::Right, palette.muted);
            canvas.hit(line, Hit::Entry(index));
        }
        if let Some(entry) = self.entry() {
            self.preview(canvas, entry);
        }
    }

    /// The selected entry in large, on the right.
    fn preview(&self, canvas: &mut Canvas, entry: &Entry) {
        let palette = canvas.palette;
        let left = EDGE + LIST + 18.0;
        let width = PANEL.0 - EDGE - left;
        let line = canvas.at(left - 9.0, TOP + 4.0, 1.0, LINE * LINES as f32 - 8.0);
        canvas.fill("line", line, 0.5, palette.text.alpha(0.12));
        let place = canvas.at(left, TOP + 8.0, width, PREVIEW);
        if entry.kind == Kind::Answer {
            canvas.text("answer", place, &entry.name, 30.0, true, Align::Center, palette.text);
        } else {
            match self.picture(entry, true) {
                Some(image) => {
                    let place = place.centered(PREVIEW, PREVIEW);
                    canvas.cover(("preview", &entry.open), place, image, 0.0);
                }
                None => self.icon(canvas, "large", entry, place.centered(72.0, 72.0)),
            }
        }
        let name = canvas.at(left, TOP + PREVIEW + 18.0, width, 24.0);
        let id = ("large name", &entry.open);
        if entry.kind != Kind::Answer {
            canvas.text(id, name, &entry.name, 15.0, true, Align::Center, palette.text);
        }
        let below = match entry.kind {
            Kind::Answer | Kind::File | Kind::Folder | Kind::Web => entry.note.as_str(),
            other => kind_name(other),
        };
        let place = canvas.at(left, TOP + PREVIEW + 42.0, width, 20.0);
        let id = ("below", &entry.open);
        canvas.text(id, place, below, 12.0, false, Align::Center, palette.muted);
        let what = match entry.kind {
            Kind::Answer => "Enter copies it",
            Kind::Timer(_) => "Enter starts it",
            Kind::Theme(_) | Kind::Style(_) => "Enter puts it on",
            Kind::Web => "Enter opens your browser",
            Kind::Session(session) if session.closes_everything() => "Enter, then a yes",
            _ => "Enter opens it",
        };
        let place = canvas.at(left, TOP + LINE * LINES as f32 - 26.0, width, 20.0);
        canvas.text("what", place, what, 11.5, false, Align::Center, palette.muted);
    }

    fn scroll_bar(&self, canvas: &mut Canvas) {
        let most = self.most_top();
        if most == 0 {
            return;
        }
        let (from, whole) = match self.is_grid() {
            true => (self.below(), CELL.1 * self.rows() as f32),
            false => (TOP, LINE * LINES as f32),
        };
        let (from, whole) = (from + 6.0, whole - 12.0);
        let rows = (most + self.rows()) as f32;
        let height = (whole * self.rows() as f32 / rows).max(28.0);
        let y = from + (whole - height) * self.top as f32 / most as f32;
        let x = if self.is_grid() { PANEL.0 - 11.0 } else { EDGE + LIST + 7.5 };
        let bar = canvas.at(x, y, 4.0, height);
        canvas.fill("scroll bar", bar, 2.0, canvas.palette.text.alpha(0.22));
    }

    fn footer(&self, canvas: &mut Canvas, pins: &[Pin]) {
        let palette = canvas.palette;
        let y = PANEL.1 - 48.0;
        if let Some(session) = self.asks {
            let place = canvas.at(EDGE + 8.0, y, 360.0, 32.0);
            let text = format!("{}? Open programs get closed.", session.name());
            canvas.text("question", place, &text, 13.5, true, Align::Left, palette.text);
            let yes = canvas.at(PANEL.0 - EDGE - 190.0, y, 100.0, 32.0);
            canvas.chip(Hit::Yes, yes, session.name(), true);
            let no = canvas.at(PANEL.0 - EDGE - 82.0, y, 82.0, 32.0);
            canvas.chip(Hit::No, no, "Cancel", false);
            return;
        }
        let power = canvas.at(PANEL.0 - EDGE - 34.0, y - 1.0, 34.0, 34.0);
        canvas.button(Hit::Power, power, Glyph::Power, true);
        if self.power {
            let mut x = PANEL.0 - EDGE - 44.0;
            for session in Session::ALL.into_iter().rev() {
                let width = canvas.measure.width(session.name(), 12.5, true) + 28.0;
                x -= width;
                let chip = canvas.at(x, y, width, 32.0);
                canvas.chip(Hit::Session(session), chip, session.name(), false);
                x -= 8.0;
            }
            return;
        }
        let Some(entry) = self.entry() else { return };
        let mut x = EDGE;
        let mut chip = |hit: Hit, text: &str| {
            let width = canvas.measure.width(text, 12.5, true) + 28.0;
            let place = canvas.at(x, y, width, 32.0);
            canvas.chip(hit, place, text, false);
            x += width + 8.0;
        };
        match entry.kind {
            Kind::App => {
                chip(Hit::Open, "Open");
                if entry.admin {
                    chip(Hit::Admin, "Run as administrator");
                }
                let pinned = pins.iter().any(|p| entry.is_same_as(p));
                chip(Hit::Pin, if pinned { "Remove from the bar" } else { "Keep on the bar" });
            }
            Kind::File | Kind::Folder => {
                chip(Hit::Open, "Open");
                if entry.admin {
                    chip(Hit::Admin, "Run as administrator");
                }
                chip(Hit::Show, "Show in its folder");
            }
            Kind::Setting => chip(Hit::Open, "Open"),
            Kind::Answer => chip(Hit::Open, "Copy"),
            Kind::Timer(_) => chip(Hit::Open, "Start"),
            Kind::Theme(_) | Kind::Style(_) => chip(Hit::Open, "Use"),
            Kind::Web => chip(Hit::Open, "Search"),
            Kind::Session(session) => chip(Hit::Open, session.name()),
        }
        // The name in full, because the one below the icon may be cut off.
        let place = canvas.at(x + 8.0, y, PANEL.0 - EDGE - 52.0 - x, 32.0);
        if self.is_grid() {
            canvas.text("count", place, &entry.name, 12.5, false, Align::Right, palette.muted);
        }
    }
}

const fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Answer => "Answer",
        Kind::Timer(_) => "Timer",
        Kind::Theme(_) => "Theme",
        Kind::Style(_) => "Style",
        Kind::Web => "Web",
        Kind::App => "App",
        Kind::Setting => "Setting",
        Kind::Session(_) => "Power",
        Kind::Folder => "Folder",
        Kind::File => "File",
    }
}

const fn sign(session: Session) -> Glyph {
    match session {
        Session::Lock => Glyph::Lock,
        Session::Sleep => Glyph::Moon,
        Session::SignOut => Glyph::Leave,
        Session::Restart => Glyph::Again,
        Session::ShutDown => Glyph::Power,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Touch;
    use crate::color::Palette;
    use crate::frame::Estimate;

    fn start(count: usize) -> Start {
        let mut start = Start { most_used: true, ..Default::default() };
        let app = |n: usize| Entry::app(format!("App {n:03}"), &format!("id{n}"), None);
        start.set_apps((0..count).map(app).collect());
        start.opened();
        start
    }

    fn name(start: &Start) -> String {
        start.selected().map(|e| e.name.clone()).unwrap_or_default()
    }

    #[test]
    fn keys_walk_through_the_grid() {
        let mut start = start(100);
        for (key, wanted) in [
            (Key::Up, 0),
            (Key::Down, 6),
            (Key::Right, 7),
            (Key::Left, 6),
            (Key::Up, 0),
            (Key::End, 99),
            (Key::Down, 99),
            (Key::Home, 0),
            (Key::PageDown, 18),
            (Key::PageUp, 0),
        ] {
            assert_eq!(start.key(key), Step::Stay);
            assert_eq!(name(&start), format!("App {wanted:03}"), "{key:?}");
            assert!(start.visible().any(|(i, _)| i == wanted), "{key:?} left the view");
        }
        // Walking down by keys and scrolling never shows an empty row.
        assert!(start.scroll(-100) && !start.scroll(-1));
        assert_eq!(start.visible().last().unwrap().0, 99);
    }

    /// Opens the apps with these numbers so often, and starts again.
    fn used(count: usize, often: &[(usize, u32)]) -> Start {
        let mut start = start(count);
        for (app, times) in often {
            for _ in 0..*times {
                start.usage.add(&format!(r"shell:AppsFolder\id{app}"));
            }
        }
        start.opened();
        start
    }

    #[test]
    fn the_apps_that_are_used_most_have_a_row_above_all_others() {
        let mut start = used(100, &[(50, 2), (7, 5), (30, 1)]);
        let names = |s: &Start| s.list.iter().take(5).map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&start), ["App 007", "App 050", "App 030", "App 000", "App 001"]);
        assert_eq!(start.list.len(), 103, "all apps are complete below");
        // One of the four rows is theirs, and it stays when the others scroll.
        assert_eq!(start.visible().count(), 3 + 3 * COLUMNS);
        assert!(start.scroll(-100));
        assert_eq!(start.visible().next().unwrap().1.name, "App 007");
        assert_eq!(start.visible().last().unwrap().1.name, "App 099");
        // Nobody has more than one row.
        let many: Vec<_> = (0..20).map(|n| (n, 1)).collect();
        assert_eq!(used(100, &many).often, COLUMNS);
        // Without the row, or before anything was opened, there is only the grid.
        start.most_used = false;
        start.opened();
        assert_eq!((start.often, name(&start)), (0, "App 000".into()));
        assert_eq!(used(10, &[]).often, 0);
    }

    #[test]
    fn keys_walk_between_the_two_parts() {
        let mut start = used(100, &[(50, 2), (7, 5), (30, 1)]);
        for (key, wanted) in [
            (Key::Right, 1),
            (Key::Down, 4),
            (Key::Up, 1),
            (Key::Down, 4),
            (Key::Down, 10),
            (Key::End, 102),
            (Key::PageUp, 90),
            (Key::Home, 0),
            (Key::PageDown, 3),
            (Key::PageDown, 15),
            (Key::PageUp, 3),
            (Key::PageUp, 0),
            (Key::Up, 0),
            // From a place that has nothing above it, the last one is next.
            (Key::Down, 3),
            (Key::Left, 2),
            (Key::Right, 3),
            (Key::Right, 4),
            (Key::Right, 5),
            (Key::Right, 6),
            (Key::Right, 7),
            (Key::Up, 2),
        ] {
            start.key(key);
            assert_eq!(start.selected, wanted, "{key:?}");
            assert!(start.visible().any(|(i, _)| i == wanted), "{key:?} left the view");
        }
        // The same app is in both parts, and the selection stays in its own.
        start.key(Key::Home);
        start.key(Key::Down);
        let apps = start.apps.iter().skip(1).cloned().collect();
        start.select(3 + 7);
        start.set_apps(apps);
        assert_eq!((start.selected, name(&start).as_str()), (3 + 6, "App 007"));
    }

    #[test]
    fn only_a_program_opens_as_administrator() {
        let mut start = start(0);
        let exe = || Some(r"c:\a.exe".to_string());
        start.set_apps(vec![Entry::app("A".into(), "a", exe()), Entry::app("B".into(), "b", None)]);
        start.opened();
        assert!(matches!(start.key(Key::AdminEnter), Step::Admin(e) if e.name == "A"));
        assert!(matches!(start.act(&Hit::Admin), Step::Admin(_)));
        start.key(Key::Right);
        assert!(matches!(start.key(Key::AdminEnter), Step::Open(e) if e.name == "B"));
        let admin = |path: &str, folder| Entry::file("x".into(), path.into(), folder).admin;
        assert!(admin(r"c:\x.EXE", false) && admin(r"c:\x.bat", false));
        assert!(!admin(r"c:\x.txt", false) && !admin(r"c:\x.exe", true) && !admin("x", false));
    }

    #[test]
    fn typing_searches_and_escape_goes_back_step_by_step() {
        let mut start = start(30);
        start.typed("app 02");
        assert_eq!(name(&start), "App 020");
        assert_eq!(start.looks_for().as_deref(), Some("app 02"));
        start.key(Key::Backspace(false));
        assert_eq!(start.query.text(), "app 0");
        start.key(Key::Backspace(true));
        assert_eq!(start.query.text(), "app ");
        assert_eq!(start.key(Key::Escape), Step::Stay);
        assert!(start.is_grid());
        assert_eq!(start.key(Key::Escape), Step::Close);
        start.typed(" ");
        assert!(start.query.is_empty());
        start.typed(&"x".repeat(500));
        assert_eq!(start.query.text().len(), LONGEST);
        start.key(Key::Escape);
        start.typed("2*4\r");
        assert_eq!(name(&start), "8");
    }

    #[test]
    fn the_text_can_be_edited_while_the_list_keeps_up_and_down() {
        let mut start = start(30);
        start.typed("app 02");
        start.key(Key::Down);
        assert_eq!(name(&start), "App 021");
        // To the side, the keys belong to the text now.
        start.key(Key::Left);
        start.key(Key::Delete);
        assert_eq!(start.query.text(), "app 0");
        start.key(Key::Caret(Go::Down, true));
        assert_eq!(start.selected, 1);
        start.key(Key::SelectAll);
        assert_eq!(start.selected_text(), Some("app 0"));
        assert_eq!(start.selected, 1, "selecting text is no new search");
        start.typed("x");
        assert_eq!((start.query.text(), start.selected), ("x", 0));
        start.key(Key::SelectAll);
        start.key(Key::Delete);
        assert!(start.is_grid() && start.query.is_empty());
        // Without text, the arrows walk through the grid again.
        start.key(Key::Right);
        assert_eq!(start.selected, 1);
    }

    #[test]
    fn a_file_that_the_index_lists_twice_is_shown_once() {
        let mut start = start(3);
        start.typed("notes");
        let file = || Entry::file("notes".into(), "c:\\notes".into(), false);
        start.set_files("notes", vec![file(), file()]);
        assert_eq!(start.list.iter().filter(|e| e.name == "notes").count(), 1);
    }

    #[test]
    fn late_files_do_not_move_the_selection() {
        let mut start = start(8);
        start.typed("app");
        start.key(Key::Down);
        start.key(Key::Down);
        let chosen = name(&start);
        let file = |n: &str| Entry::file(n.into(), format!(r"c:\{n}"), false);
        start.set_files("ap", vec![file("app.txt")]);
        assert!(start.files.is_empty(), "an answer to an old question");
        start.set_files("app", vec![file("app"), file("app.txt")]);
        assert_eq!(name(&start), chosen);
        assert!(start.list.iter().any(|e| e.name == "app.txt"));
    }

    #[test]
    fn a_restart_needs_a_yes() {
        let mut start = start(3);
        start.typed("restart");
        assert_eq!(start.key(Key::Enter), Step::Stay);
        assert_eq!(start.key(Key::Down), Step::Stay);
        assert_eq!(start.act(&Hit::Yes), Step::Stay, "the question is gone");
        assert_eq!(start.key(Key::Home), Step::Stay);
        assert_eq!(start.key(Key::Enter), Step::Stay);
        assert_eq!(start.key(Key::Enter), Step::Do(Session::Restart));
        assert_eq!(start.act(&Hit::Session(Session::Lock)), Step::Do(Session::Lock));
    }

    #[test]
    fn pictures_are_asked_for_once_and_file_pictures_are_dropped() {
        let mut start = start(100);
        assert_eq!(start.missing_pictures(96).len(), COLUMNS * ROWS);
        assert!(start.missing_pictures(96).is_empty());
        start.set_picture(r"shell:AppsFolder\id0".into(), false, ImageId(1));
        start.typed("notes");
        start.set_files("notes", vec![Entry::file("notes".into(), "c:\\notes".into(), false)]);
        assert_eq!(start.missing_pictures(96).len(), 2, "one small and one large");
        assert_eq!(start.set_picture("c:\\notes".into(), true, ImageId(2)), None);
        assert_eq!(start.closed(), [ImageId(2)]);
        assert_eq!(start.picture(&start.apps[0].clone(), false), Some(ImageId(1)));
    }

    #[test]
    fn everything_stays_inside_the_panel() {
        let palette = Palette::sample(true);
        let mut start = used(50, &[(3, 4), (8, 2)]);
        // With all chips below, and a name that needs room.
        let long = "An app with a rather long name that needs room".to_string();
        let mut apps = start.apps.clone();
        apps.push(Entry::app(long, "id3", Some("c:\\a.exe".into())));
        apps.retain(|a| a.name != "App 003");
        start.set_apps(apps);
        start.engine = Engine::Google;
        for text in ["", "app", "2+2", "zzz", "restart", "timer 5", "10 km", "theme", "style"] {
            start.opened();
            start.typed(text);
            for power in [false, true] {
                start.power = power;
                let rect = DipRect::new(100.0, 50.0, PANEL.0, PANEL.1);
                let mut canvas =
                    Canvas::new("start", rect, None, &palette, &Estimate, Touch::default());
                start.panel(&mut canvas, &[]);
                let mut ids: Vec<_> = canvas.nodes.iter().map(|n| n.id).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), canvas.nodes.len(), "an id is used twice: {text}");
                for node in &canvas.nodes {
                    let r = node.rect;
                    assert!(r.x >= rect.x && r.x + r.width <= rect.x + rect.width + 0.1, "{text}");
                    assert!(r.y >= rect.y && r.y + r.height <= rect.y + rect.height, "{text}");
                }
            }
        }
    }
}
