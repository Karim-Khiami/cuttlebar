//! Start: all apps in a grid, and a list of matches as soon as something is
//! typed. A panel like the pill's, but it also takes the keyboard.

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
pub const PANEL: (f32, f32) = (680.0, 494.0);
const EDGE: f32 = 20.0;
const TOP: f32 = 74.0;
const COLUMNS: usize = 6;
const ROWS: usize = 4;
const CELL: (f32, f32) = ((PANEL.0 - 2.0 * EDGE) / COLUMNS as f32, 90.0);
/// Rows of the list with matches.
const LINES: usize = 8;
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
    /// What is shown: the whole grid, or the matches.
    list: Vec<Entry>,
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

    fn refresh(&mut self) {
        let before = self.entry().map(|e| e.open.clone());
        self.list = if self.is_grid() {
            // The apps that are opened most fill the first row.
            let mut often: Vec<_> =
                self.apps.iter().filter(|a| self.usage.count(&a.open) > 0).collect();
            often.sort_by_key(|a| std::cmp::Reverse(self.usage.count(&a.open)));
            often.truncate(COLUMNS);
            let rest = self.apps.iter().filter(|a| !often.contains(a));
            often.iter().copied().chain(rest).cloned().collect()
        } else {
            find(self.query.text(), &self.apps, &self.files, &self.usage, self.engine)
        };
        // Files arrive late. What the user has selected stays selected.
        let place = before.and_then(|open| self.list.iter().position(|e| e.open == open));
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
        let across = if self.is_grid() { COLUMNS } else { 1 };
        let page = across * (self.rows() - 1);
        let last = self.list.len().saturating_sub(1);
        let to = |place: usize| Some(place.min(last));
        let place = match key {
            Key::Up if self.selected < across => Some(self.selected),
            Key::Up => to(self.selected - across),
            Key::Down => to(self.selected + across),
            Key::Left | Key::BackTab => to(self.selected.saturating_sub(1)),
            Key::Right | Key::Tab => to(self.selected + 1),
            Key::Home => to(0),
            Key::End => to(last),
            Key::PageUp => to(self.selected.saturating_sub(page)),
            Key::PageDown => to(self.selected + page),
            _ => None,
        };
        if let Some(place) = place {
            self.selected = place;
            self.keep_in_sight();
            return Step::Stay;
        }
        match key {
            Key::Enter => self.open(),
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

    fn rows(&self) -> usize {
        if self.is_grid() { ROWS } else { LINES }
    }

    /// Rows that can be scrolled past.
    fn most_top(&self) -> usize {
        let across = if self.is_grid() { COLUMNS } else { 1 };
        self.list.len().div_ceil(across).saturating_sub(self.rows())
    }

    fn keep_in_sight(&mut self) {
        let across = if self.is_grid() { COLUMNS } else { 1 };
        let row = self.selected / across;
        let first = (row + 1).saturating_sub(self.rows());
        self.top = self.top.clamp(first, row).min(self.most_top());
    }

    /// Positive is up, like Windows counts the wheel.
    pub fn scroll(&mut self, rows: i32) -> bool {
        let top = self.top as i32 - rows;
        let top = top.clamp(0, self.most_top() as i32) as usize;
        std::mem::replace(&mut self.top, top) != top
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let across = if self.is_grid() { COLUMNS } else { 1 };
        self.list.iter().enumerate().skip(self.top * across).take(self.rows() * across)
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

    fn grid(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        if self.list.is_empty() {
            let place = canvas.at(EDGE, TOP, PANEL.0 - 2.0 * EDGE, 60.0);
            let text = "Reading your apps…";
            canvas.text("reading", place, text, 14.0, false, Align::Center, palette.muted);
        }
        for (index, entry) in self.visible() {
            let (column, row) = (index % COLUMNS, index / COLUMNS - self.top);
            let (x, y) = (EDGE + column as f32 * CELL.0, TOP + row as f32 * CELL.1);
            let cell = canvas.at(x, y, CELL.0, CELL.1);
            if index == self.selected {
                let tile = cell.centered(CELL.0 - 6.0, CELL.1 - 4.0);
                canvas.fill("selected", tile, 16.0, palette.lift);
            }
            let icon = canvas.at(x + (CELL.0 - ICON) / 2.0, y + 10.0, ICON, ICON);
            self.icon(canvas, "icon", entry, icon);
            let name = canvas.at(x + 8.0, y + 59.0, CELL.0 - 16.0, 20.0);
            let id = ("name", &entry.open);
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
        let whole = CELL.1 * ROWS as f32 - 12.0;
        let rows = (most + self.rows()) as f32;
        let height = (whole * self.rows() as f32 / rows).max(28.0);
        let y = TOP + 6.0 + (whole - height) * self.top as f32 / most as f32;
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
                let pinned = pins.iter().any(|p| entry.is_same_as(p));
                chip(Hit::Pin, if pinned { "Remove from the bar" } else { "Keep on the bar" });
            }
            Kind::File | Kind::Folder => {
                chip(Hit::Open, "Open");
                chip(Hit::Show, "Show in its folder");
            }
            Kind::Setting => chip(Hit::Open, "Open"),
            Kind::Answer => chip(Hit::Open, "Copy"),
            Kind::Timer(_) => chip(Hit::Open, "Start"),
            Kind::Theme(_) | Kind::Style(_) => chip(Hit::Open, "Use"),
            Kind::Web => chip(Hit::Open, "Search"),
            Kind::Session(session) => chip(Hit::Open, session.name()),
        }
        if self.is_grid() {
            let place = canvas.at(PANEL.0 - EDGE - 334.0, y, 290.0, 32.0);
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
        let mut start = Start::default();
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
        let mut start = start(50);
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
