//! Windows as tiles with a live picture of each: the previews above an app's
//! icon, the strip at the side, and the list of all windows behind Alt+Tab.

use crate::apps::{App, WindowInfo};
use crate::canvas::{Canvas, Hit};
use crate::frame::{Align, Content, ImageId};
use crate::glyph::Glyph;
use crate::keyboard::Key;
use crate::search::score;

/// Room around the tiles, and the gap between two of them.
const EDGE: f32 = 12.0;
const GAP: f32 = 8.0;
/// Inside a tile: the edge, and the line with the icon and the title.
const INSET: f32 = 8.0;
const HEAD: f32 = 30.0;
/// The line above the list where the typed text appears.
const FIELD: f32 = 44.0;
const NARROWEST: f32 = 150.0;

/// Which tiles fit into some room, and how large they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    tile: (f32, f32),
}

impl Grid {
    /// Takes the largest tiles that fit. `widest` limits them.
    pub fn fit(count: usize, room: (f32, f32), widest: f32) -> Self {
        let count = count.max(1);
        let mut width = widest;
        loop {
            let tile = (width, (width - 2.0 * INSET) * 0.6 + HEAD + INSET);
            let across = |all: f32, one: f32| ((all - 2.0 * EDGE + GAP) / (one + GAP)).max(1.0);
            let most = (across(room.0, tile.0) as usize).min(count);
            let rows = count.div_ceil(most);
            // The same number in every row, as far as possible.
            let grid = Self { columns: count.div_ceil(rows), rows, tile };
            if grid.size().1 <= room.1 || width <= NARROWEST {
                return grid;
            }
            width *= 0.94;
        }
    }

    pub fn size(&self) -> (f32, f32) {
        let all = |count: usize, one: f32| count as f32 * (one + GAP) - GAP + 2.0 * EDGE;
        (all(self.columns, self.tile.0), all(self.rows, self.tile.1))
    }

    fn place(&self, index: usize) -> (f32, f32) {
        let (column, row) = (index % self.columns, index / self.columns);
        (EDGE + column as f32 * (self.tile.0 + GAP), EDGE + row as f32 * (self.tile.1 + GAP))
    }
}

/// A window and the icon of its app.
#[derive(Clone, Copy)]
pub struct Tile<'a> {
    pub window: &'a WindowInfo,
    pub image: Option<ImageId>,
}

/// Draws the tiles, `down` below the panel's upper edge.
pub fn show(canvas: &mut Canvas, grid: Grid, tiles: &[Tile], selected: Option<isize>, down: f32) {
    let palette = canvas.palette;
    for (index, Tile { window, image }) in tiles.iter().enumerate() {
        let (x, y) = grid.place(index);
        let (width, height) = grid.tile;
        let place = canvas.at(x, y + down, width, height);
        let (hit, cross) = (Hit::Window(window.handle), Hit::CloseWindow(window.handle));
        let over = canvas.is_over(&hit) || canvas.is_over(&cross);
        if over || selected == Some(window.handle) {
            canvas.fill(("light", window.handle), place, 14.0, palette.lift);
        }
        if selected == Some(window.handle) {
            let ring = Content::Ring { radius: 14.0, width: 2.0, color: palette.accent };
            canvas.add("ring", place, ring);
        }
        canvas.hit(place, hit);

        let icon = canvas.at(x + INSET + 2.0, y + down + 7.0, 16.0, 16.0);
        if let Some(image) = image {
            canvas.cover(("icon", window.handle), icon, *image, 0.0);
        }
        let room = width - 2.0 * INSET - 24.0 - if over { 24.0 } else { 0.0 };
        let title = canvas.at(x + INSET + 24.0, y + down + 1.0, room, HEAD - 2.0);
        let id = ("title", window.handle);
        canvas.text(id, title, &window.title, 12.5, false, Align::Left, palette.text);
        if over {
            let place = canvas.at(x + width - INSET - 20.0, y + down + 4.0, 22.0, 22.0);
            canvas.button(cross, place, Glyph::Cross, true);
        }

        let picture =
            canvas.at(x + INSET, y + down + HEAD, width - 2.0 * INSET, height - HEAD - INSET);
        let back = palette.text.alpha(0.07);
        canvas.fill(("back", window.handle), picture, 8.0, back);
        // Seen until the live picture covers it. A minimized window has none.
        if let Some(image) = image {
            canvas.cover(("large", window.handle), picture.centered(40.0, 40.0), *image, 0.0);
        }
        if !window.minimized {
            canvas.live(window.handle, picture);
        }
    }
}

/// What a key does in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    Close,
    Choose(isize),
}

/// The list of all windows.
#[derive(Debug, Default)]
pub struct Switcher {
    query: String,
    /// The window's number, so the choice survives when others come and go.
    selected: Option<isize>,
    /// Alt is down. Letting go of it chooses.
    pub held: bool,
}

impl Switcher {
    /// The first window is the one that is in front now, so the choice starts
    /// with the second one.
    pub fn opened(windows: &[WindowInfo], front: isize, back: bool, held: bool) -> Self {
        let mut list = Self { held, ..Self::default() };
        let ahead = windows.first().is_some_and(|w| w.handle == front);
        list.selected = match (back, ahead) {
            (true, _) => windows.last(),
            (false, true) if held => windows.get(1).or(windows.first()),
            _ => windows.first(),
        }
        .map(|w| w.handle);
        list
    }

    /// The windows that fit the typed text, in the order of their last use.
    pub fn matches<'a>(&self, windows: &'a [WindowInfo], apps: &[App]) -> Vec<Tile<'a>> {
        let query = self.query.trim().to_lowercase();
        let fits = |tile: &Tile, name: &str| {
            query.is_empty()
                || score(&query, &tile.window.title.to_lowercase()).is_some()
                || score(&query, &name.to_lowercase()).is_some()
        };
        windows
            .iter()
            .filter_map(|window| {
                let app = apps.iter().find(|a| a.windows.iter().any(|w| w.handle == window.handle));
                let tile = Tile { window, image: app.and_then(|a| a.image) };
                fits(&tile, app.map_or("", |a| &a.name)).then_some(tile)
            })
            .collect()
    }

    pub fn chosen(&self, shown: &[isize]) -> Option<isize> {
        self.selected.filter(|s| shown.contains(s)).or(shown.first().copied())
    }

    pub fn select(&mut self, window: isize) {
        self.selected = Some(window);
    }

    pub fn typed(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()).take(40));
    }

    /// `shown` are the windows in the list right now.
    pub fn key(&mut self, key: Key, shown: &[isize], columns: usize) -> Step {
        let key = key.plain();
        let here = self.chosen(shown).and_then(|s| shown.iter().position(|w| *w == s));
        let mut go = |index: Option<usize>| {
            self.selected = index.and_then(|i| shown.get(i)).copied().or(self.selected);
        };
        let (here, count) = (here.unwrap_or(0), shown.len());
        match key {
            Key::Escape if self.query.is_empty() => return Step::Close,
            Key::Escape => self.query.clear(),
            Key::Enter => return self.chosen(shown).map_or(Step::Close, Step::Choose),
            Key::Backspace(true) => self.query.clear(),
            Key::Backspace(false) => {
                self.query.pop();
            }
            _ if count == 0 => {}
            Key::Tab | Key::Right => go(Some((here + 1) % count)),
            Key::BackTab | Key::Left => go(Some((here + count - 1) % count)),
            Key::Up => go(here.checked_sub(columns)),
            Key::Down => go(Some((here + columns).min(count - 1))),
            Key::Home | Key::PageUp => go(Some(0)),
            Key::End | Key::PageDown => go(Some(count - 1)),
            _ => {}
        }
        Step::Stay
    }

    /// The size of the whole panel.
    pub fn size(grid: Grid) -> (f32, f32) {
        let (width, height) = grid.size();
        (width.max(380.0), height + FIELD)
    }

    pub fn panel(&self, canvas: &mut Canvas, grid: Grid, tiles: &[Tile]) {
        let palette = canvas.palette;
        let sign = canvas.at(EDGE + 10.0, 15.0, 18.0, 18.0);
        canvas.glyph("magnifier", sign, Glyph::Search, palette.muted);
        let place = canvas.at(EDGE + 38.0, 9.0, canvas.rect.width - 2.0 * EDGE - 48.0, 30.0);
        let (text, color) = match (self.query.is_empty(), tiles.is_empty()) {
            (true, _) => ("Type to filter".to_string(), palette.muted),
            (false, false) => (self.query.clone(), palette.text),
            (false, true) => (format!("{} (no window fits)", self.query), palette.text),
        };
        canvas.text("query", place, &text, 14.0, false, Align::Left, color);
        let shown: Vec<_> = tiles.iter().map(|t| t.window.handle).collect();
        show(canvas, grid, tiles, self.chosen(&shown), FIELD - EDGE / 2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(handle: isize, title: &str) -> WindowInfo {
        WindowInfo {
            handle,
            title: title.into(),
            app_id: None,
            relaunch: None,
            exe: String::new(),
            minimized: false,
            full: None,
            calling: false,
        }
    }

    #[test]
    fn every_number_of_windows_fits_a_laptop() {
        for count in 1..=40 {
            let grid = Grid::fit(count, (1400.0, 760.0), 280.0);
            let (width, height) = grid.size();
            assert!(width <= 1400.0 && height <= 760.0, "{count}: {grid:?} {width}x{height}");
            assert!(grid.columns * grid.rows >= count);
            assert!(grid.columns * (grid.rows - 1) < count, "{count}: an empty row");
        }
        assert_eq!(Grid::fit(1, (1400.0, 760.0), 280.0).columns, 1);
    }

    #[test]
    fn the_list_starts_with_the_window_before_this_one() {
        let windows = [window(1, "a"), window(2, "b"), window(3, "c")];
        let first = |front, back, held| {
            Switcher::opened(&windows, front, back, held).chosen(&[1, 2, 3]).unwrap()
        };
        assert_eq!(first(1, false, true), 2);
        assert_eq!(first(1, true, true), 3);
        // The desktop is in front.
        assert_eq!(first(77, false, true), 1);
        assert_eq!(first(1, false, false), 1);
        assert_eq!(Switcher::opened(&[], 0, false, true).chosen(&[]), None);
        assert_eq!(Switcher::opened(&windows[..1], 1, false, true).chosen(&[1]), Some(1));
    }

    #[test]
    fn typing_filters_and_keys_walk() {
        let windows = [window(1, "Budget.xlsx"), window(2, "Notes"), window(3, "Holiday notes")];
        let mut list = Switcher::opened(&windows, 1, false, true);
        let shown = |list: &Switcher| -> Vec<isize> {
            list.matches(&windows, &[]).iter().map(|t| t.window.handle).collect()
        };
        list.typed("NOT");
        assert_eq!(shown(&list), [2, 3]);
        assert_eq!(list.key(Key::Tab, &[2, 3], 2), Step::Stay);
        assert_eq!(list.chosen(&[2, 3]), Some(3));
        list.key(Key::Tab, &[2, 3], 2);
        assert_eq!(list.chosen(&[2, 3]), Some(2));
        list.typed("zz");
        assert_eq!(shown(&list), []);
        assert_eq!(list.key(Key::Enter, &[], 1), Step::Close);
        assert_eq!(list.key(Key::Escape, &[], 1), Step::Stay);
        assert_eq!(shown(&list), [1, 2, 3]);
        assert_eq!(list.key(Key::Enter, &[1, 2, 3], 2), Step::Choose(2));
        assert_eq!(list.key(Key::Down, &[1, 2, 3], 2), Step::Stay);
        assert_eq!(list.chosen(&[1, 2, 3]), Some(3));
        // The chosen window closes.
        assert_eq!(list.chosen(&[1, 2]), Some(1));
        assert_eq!(list.key(Key::Escape, &[1, 2], 2), Step::Close);
    }
}
