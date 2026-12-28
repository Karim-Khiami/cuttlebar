//! A place to write something down, opened from the lower right corner of the
//! screen. There is only one note, and it is a plain text file.

use std::ops::Range;

use crate::canvas::{Canvas, Hit};
use crate::field::{CHOSEN, Cursor, left_of, nearest, word_at};
use crate::frame::{Align, Measure};
use crate::glyph::Glyph;
use crate::keyboard::{Go, Key};

pub const PANEL: (f32, f32) = (340.0, 330.0);
const EDGE: f32 = 18.0;
const TOP: f32 = 54.0;
const LINE: f32 = 20.0;
const LINES: usize = 12;
const SIZE: f32 = 13.5;
const ROOM: f32 = PANEL.0 - 2.0 * EDGE;
/// In bytes. Enough for several pages.
const LONGEST: usize = 20_000;

#[derive(Debug, Default)]
pub struct Note {
    text: String,
    cursor: Cursor,
    /// The parts of the text that are one line each.
    lines: Vec<Range<usize>>,
    top: usize,
    /// What was there before "Clear".
    before: Option<String>,
    changed: bool,
}

impl Note {
    pub fn new(text: String, measure: &dyn Measure) -> Self {
        let text = text.replace('\r', "");
        let mut note = Self { cursor: Cursor::at(text.len()), text, ..Self::default() };
        note.wrap(measure);
        note
    }

    pub fn opened(&mut self) {
        self.cursor = Cursor::at(self.text.len());
        self.follow();
    }

    /// The text, if it isn't on the disk yet.
    pub fn unsaved(&mut self) -> Option<String> {
        std::mem::take(&mut self.changed).then(|| self.text.clone())
    }

    pub fn is_unsaved(&self) -> bool {
        self.changed
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn typed(&mut self, new: &str, measure: &dyn Measure) {
        let new = new.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
        let new: String = new.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        let part = self.cursor.range();
        if new.is_empty() || self.text.len() - part.len() + new.len() > LONGEST {
            return;
        }
        self.text.replace_range(part.clone(), &new);
        self.cursor = Cursor::at(part.start + new.len());
        self.before = None;
        self.edited(measure);
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.cursor.selects().then(|| &self.text[self.cursor.range()])
    }

    /// False for keys that the note has no use for.
    pub fn key(&mut self, key: Key, measure: &dyn Measure) -> bool {
        let line = self.line();
        let last = self.lines.len() - 1;
        let (go, select) = match key {
            Key::Up => (Go::Up, false),
            Key::Down => (Go::Down, false),
            Key::Home => (Go::Home, false),
            Key::End => (Go::End, false),
            Key::Caret(go, select) => (go, select),
            Key::Enter => {
                self.typed("\n", measure);
                return true;
            }
            Key::Backspace(_) | Key::Delete => {
                let part = self.cursor.erased(&self.text, key);
                self.remove(part, measure);
                return true;
            }
            // Only a place for the match below.
            _ => (Go::Left, false),
        };
        let place = match (key, go) {
            (Key::PageUp, _) => self.same_place_in(line.saturating_sub(LINES), measure),
            (Key::PageDown, _) => self.same_place_in((line + LINES).min(last), measure),
            (_, Go::Up) if line > 0 => self.same_place_in(line - 1, measure),
            (_, Go::Down) if line < last => self.same_place_in(line + 1, measure),
            (_, Go::Up) => 0,
            (_, Go::Down) => self.text.len(),
            (_, Go::Home) => self.lines[line].start,
            (_, Go::End) => self.end_of(line),
            _ if self.cursor.walk(&self.text, key) => {
                self.follow();
                return true;
            }
            _ => return false,
        };
        self.cursor.go_to(place, select);
        self.follow();
        true
    }

    /// "Clear", or its opposite right after it.
    pub fn clear(&mut self, measure: &dyn Measure) {
        let old = std::mem::take(&mut self.text);
        match self.before.take() {
            Some(before) => self.text = before,
            None => self.before = Some(old),
        }
        self.cursor = Cursor::at(self.text.len());
        self.edited(measure);
    }

    /// Puts the caret where the pointer is. Both are in the panel. With
    /// `select`, the pointer is being dragged.
    pub fn point(&mut self, x: f32, y: f32, select: bool, measure: &dyn Measure) {
        let row = ((y - TOP) / LINE).floor() as isize;
        // Above and below the page there may be more lines.
        let row = row.clamp(-1, LINES as isize);
        let line = self.top.saturating_add_signed(row).min(self.lines.len() - 1);
        self.cursor.go_to(self.place_in(line, x - EDGE, measure), select);
        self.follow();
    }

    /// For a second click at the same place, and for a third one.
    pub fn select(&mut self, clicks: u32) {
        let place = self.cursor.caret;
        self.cursor = Cursor::over(match clicks {
            2 => word_at(&self.text, place),
            _ => {
                let start = self.text[..place].rfind('\n').map_or(0, |i| i + 1);
                let end = self.text[place..].find('\n').map_or(self.text.len(), |i| place + i);
                start..end
            }
        });
    }

    pub fn scroll(&mut self, rows: i32) -> bool {
        let last = self.lines.len().saturating_sub(LINES);
        let top = self.top.saturating_add_signed(-rows as isize).min(last);
        std::mem::replace(&mut self.top, top) != top
    }

    fn remove(&mut self, part: Range<usize>, measure: &dyn Measure) {
        if !part.is_empty() {
            self.cursor = Cursor::at(part.start);
            self.text.replace_range(part, "");
            self.before = None;
            self.edited(measure);
        }
    }

    fn edited(&mut self, measure: &dyn Measure) {
        self.changed = true;
        self.wrap(measure);
        self.follow();
    }

    /// The line with the caret. At a place where a long line was broken, that is
    /// the lower one.
    fn line(&self) -> usize {
        self.lines.iter().rposition(|l| l.start <= self.cursor.caret).unwrap_or(0)
    }

    /// The last place in a line. A broken one ends before its last space,
    /// because the place behind it is on the next line.
    fn end_of(&self, line: usize) -> usize {
        let end = self.lines[line].end;
        let broken = self.lines.get(line + 1).is_some_and(|next| next.start == end);
        if broken { left_of(&self.text, end) } else { end }
    }

    /// The place in another line that is right above or below the caret.
    fn same_place_in(&self, line: usize, measure: &dyn Measure) -> usize {
        let now = self.lines[self.line()].start;
        let x = measure.width(&self.text[now..self.cursor.caret], SIZE, false);
        self.place_in(line, x, measure)
    }

    /// The place between two letters that is closest to `x`.
    fn place_in(&self, line: usize, x: f32, measure: &dyn Measure) -> usize {
        nearest(&self.text, self.lines[line].start..self.end_of(line), x, SIZE, measure)
    }

    /// Keeps the caret in view.
    fn follow(&mut self) {
        let line = self.line();
        self.top = self.top.clamp((line + 1).saturating_sub(LINES), line);
        self.scroll(0);
    }

    fn wrap(&mut self, measure: &dyn Measure) {
        self.lines.clear();
        let mut start = 0;
        for paragraph in self.text.split('\n') {
            let end = start + paragraph.len();
            let mut from = start;
            loop {
                let rest = &self.text[from..end];
                let fits = |part: &str| measure.width(part.trim_end(), SIZE, false) <= ROOM;
                if fits(rest) {
                    self.lines.push(from..end);
                    break;
                }
                // After a space if possible, and in the middle of a long word.
                let spaces = rest.match_indices(' ').map(|(i, _)| i + 1);
                let word = spaces.take_while(|i| fits(&rest[..*i])).last();
                let letters = || {
                    let ends = rest.char_indices().map(|(i, c)| i + c.len_utf8());
                    let mut fitting = ends.clone().take_while(|i| fits(&rest[..*i]));
                    // At least one letter, or this would never end.
                    let first = ends.clone().next().unwrap_or(rest.len());
                    fitting.by_ref().last().unwrap_or(first)
                };
                let cut = word.unwrap_or_else(letters);
                self.lines.push(from..from + cut);
                from += cut;
            }
            start = end + 1;
        }
    }

    pub fn panel(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        let title = canvas.at(EDGE, 12.0, 150.0, 32.0);
        canvas.text("title", title, "Quick note", 15.0, true, Align::Left, palette.text);
        let cross = canvas.at(PANEL.0 - 46.0, 12.0, 32.0, 32.0);
        canvas.button(Hit::Close, cross, Glyph::Cross, true);
        if !self.text.is_empty() || self.before.is_some() {
            let word = if self.before.is_some() { "Bring it back" } else { "Clear" };
            let width = canvas.measure.width(word, 12.5, true) + 26.0;
            let place = canvas.at(PANEL.0 - 52.0 - width, 14.0, width, 28.0);
            canvas.chip(Hit::Clear, place, word, false);
        }
        let page = canvas.at(EDGE, TOP, ROOM, LINES as f32 * LINE);
        canvas.hit(page, Hit::Text);
        if self.text.is_empty() {
            let place = canvas.at(EDGE, TOP, ROOM, LINE);
            let hint = "Write something. It is saved by itself.";
            canvas.text("hint", place, hint, SIZE, false, Align::Left, palette.muted.alpha(0.6));
        }
        // Every line in view has the same parts, also an empty one. A part that
        // comes or goes would fade, and typing has to show at once.
        let caret = self.line();
        let chosen = self.cursor.range();
        for (row, line) in self.lines.iter().enumerate().skip(self.top).take(LINES) {
            let place = canvas.at(EDGE, TOP + (row - self.top) as f32 * LINE, ROOM + 6.0, LINE);
            let y = place.y - canvas.rect.y;
            let id = row - self.top;
            let x = |canvas: &Canvas, to: usize| {
                let part = &self.text[line.start..to.clamp(line.start, line.end)];
                canvas.measure.width(part, SIZE, false).min(ROOM + 4.0)
            };
            let (left, right) = (x(canvas, chosen.start), x(canvas, chosen.end));
            let goes_on = chosen.end > line.end;
            let width = right - left + if goes_on { 5.0 } else { 0.0 };
            let here = chosen.start <= line.end && chosen.end > line.start;
            let back = canvas.at(EDGE + left, y, width.max(1.0), LINE);
            canvas.fill(("chosen", id), back, 3.0, palette.accent.alpha(CHOSEN));
            canvas.still(if here && self.cursor.selects() { 1.0 } else { 0.0 });
            let text = self.text[line.clone()].trim_end();
            canvas.text(("line", id), place, text, SIZE, false, Align::Left, palette.text);
            canvas.still(1.0);
            if row == caret {
                let end = x(canvas, self.cursor.caret);
                let mark = canvas.at(EDGE + end, y + 2.5, 1.5, LINE - 5.0);
                canvas.fill("caret", mark, 0.7, palette.accent);
                canvas.still(1.0);
            }
        }
        if self.lines.len() > LINES {
            let whole = LINES as f32 * LINE;
            let part = whole / self.lines.len() as f32;
            let bar =
                canvas.at(PANEL.0 - 9.0, TOP + part * self.top as f32, 4.0, part * LINES as f32);
            canvas.fill("scroll bar", bar, 2.0, palette.text.alpha(0.22));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Estimate;

    fn note(text: &str) -> Note {
        Note::new(text.into(), &Estimate)
    }

    fn press(note: &mut Note, keys: &[Key]) {
        for key in keys {
            assert!(note.key(*key, &Estimate), "{key:?}");
        }
    }

    fn lines(note: &Note) -> Vec<&str> {
        note.lines.iter().map(|l| &note.text[l.clone()]).collect()
    }

    #[test]
    fn writing_and_deleting() {
        let mut n = note("");
        n.typed("Milk and brrad", &Estimate);
        press(&mut n, &[Key::Left, Key::Left, Key::Backspace(false)]);
        n.typed("e", &Estimate);
        assert_eq!(n.text(), "Milk and bread");
        press(&mut n, &[Key::End, Key::Enter]);
        n.typed("Käse und Öl", &Estimate);
        press(&mut n, &[Key::Backspace(true), Key::Backspace(false), Key::Backspace(true)]);
        assert_eq!(n.text(), "Milk and bread\nKäse ");
        press(&mut n, &[Key::Home, Key::Delete, Key::Up, Key::Home, Key::Delete]);
        assert_eq!(n.text(), "ilk and bread\näse ");
        assert!(!n.key(Key::Escape, &Estimate) && !n.key(Key::Tab, &Estimate));
    }

    #[test]
    fn it_is_saved_once_after_a_change() {
        let mut n = note("old");
        assert_eq!(n.unsaved(), None);
        press(&mut n, &[Key::Left]);
        assert_eq!(n.unsaved(), None);
        n.typed("!", &Estimate);
        assert_eq!(n.unsaved().as_deref(), Some("ol!d"));
        assert_eq!(n.unsaved(), None);
    }

    #[test]
    fn clearing_can_be_taken_back() {
        let mut n = note("important");
        n.clear(&Estimate);
        assert_eq!(n.text(), "");
        n.clear(&Estimate);
        assert_eq!(n.text(), "important");
        n.clear(&Estimate);
        n.typed("new", &Estimate);
        n.clear(&Estimate);
        assert_eq!(n.text(), "", "after typing, the button clears again");
    }

    #[test]
    fn long_text_is_broken_into_lines_and_nothing_gets_lost() {
        let long = "Words that go on and on ".repeat(12) + "\n\n" + &"W".repeat(150) + " end";
        let mut n = note(&long);
        assert!(n.lines.len() > 8);
        assert_eq!(lines(&n).concat(), long.replace('\n', ""));
        for line in lines(&n) {
            assert!(Estimate.width(line.trim_end(), SIZE, false) <= ROOM, "{line}");
        }
        // Through all lines and back again, always to a place between letters.
        press(&mut n, &[Key::PageUp, Key::PageUp, Key::Up]);
        assert_eq!((n.cursor.caret, n.top), (0, 0));
        for _ in 0..n.lines.len() + 2 {
            press(&mut n, &[Key::Down, Key::End]);
            assert!(n.text.is_char_boundary(n.cursor.caret));
            let line = n.line();
            assert!((n.top..n.top + LINES).contains(&line));
        }
        assert_eq!(n.cursor.caret, n.text.len());
        for _ in 0..n.text.chars().count() {
            press(&mut n, &[Key::Left]);
        }
        assert_eq!(n.cursor.caret, 0);
    }

    #[test]
    fn a_click_puts_the_caret_there() {
        let mut n = note("first\nsecond line\nthird");
        let width = Estimate.width("sec", SIZE, false);
        n.point(EDGE + width + 1.0, TOP + LINE * 1.5, false, &Estimate);
        n.typed("|", &Estimate);
        assert_eq!(n.text(), "first\nsec|ond line\nthird");
        n.point(900.0, 900.0, false, &Estimate);
        n.typed("|", &Estimate);
        assert!(n.text().ends_with("third|"));
    }

    #[test]
    fn a_part_over_several_lines_can_be_selected() {
        let mut n = note("first\nsecond line\nthird");
        let x = |letters: &str| EDGE + Estimate.width(letters, SIZE, false);
        n.point(x("fi"), TOP + 5.0, false, &Estimate);
        n.point(x("sec"), TOP + LINE * 1.5, true, &Estimate);
        assert_eq!(n.selected_text(), Some("rst\nsec"));
        n.typed("X", &Estimate);
        assert_eq!((n.text(), n.selected_text()), ("fiXond line\nthird", None));
        press(&mut n, &[Key::SelectAll]);
        assert_eq!(n.selected_text(), Some("fiXond line\nthird"));
        press(&mut n, &[Key::Right, Key::Caret(Go::Up, true)]);
        assert_eq!(n.selected_text(), Some("d line\nthird"));
        press(&mut n, &[Key::Delete]);
        assert_eq!(n.text(), "fiXon");
        n.point(x("fi"), TOP, false, &Estimate);
        n.select(2);
        assert_eq!(n.selected_text(), Some("fiXon"));
        n.typed("two words\nmore", &Estimate);
        n.point(x("tw"), TOP + 1.0, false, &Estimate);
        n.select(3);
        assert_eq!(n.selected_text(), Some("two words"));
        // Nothing to bring back after typing.
        press(&mut n, &[Key::SelectAll, Key::Backspace(true)]);
        assert_eq!(n.text(), "");
    }

    #[test]
    fn dragging_below_the_page_scrolls() {
        let mut n = note(&"line\n".repeat(30));
        press(&mut n, &[Key::Caret(Go::Top, false)]);
        n.point(EDGE, TOP, false, &Estimate);
        for _ in 0..5 {
            n.point(EDGE, 900.0, true, &Estimate);
        }
        assert_eq!((n.top, n.cursor.caret), (5, 16 * 5));
        for _ in 0..9 {
            n.point(EDGE, 0.0, true, &Estimate);
        }
        assert_eq!((n.top, n.selected_text()), (0, None));
    }
}
