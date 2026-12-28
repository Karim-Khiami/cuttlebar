//! Text that is being edited: the caret, the part that is selected, and a field
//! with one line. The quick note has more lines and uses only the first part.

use std::hash::Hash;
use std::ops::Range;

use crate::canvas::Canvas;
use crate::frame::{Align, Measure};
use crate::keyboard::{Go, Key};
use crate::layout::DipRect;

/// How strong the color behind selected text is.
pub const CHOSEN: f32 = 0.34;

/// Places are in bytes and always between two letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cursor {
    /// Where the next letter goes.
    pub caret: usize,
    /// The other end of what is selected. The same place if nothing is.
    anchor: usize,
}

impl Cursor {
    pub fn at(place: usize) -> Self {
        Self { caret: place, anchor: place }
    }

    pub fn over(part: Range<usize>) -> Self {
        Self { caret: part.end, anchor: part.start }
    }

    /// What is selected, from its left end to its right one.
    pub fn range(self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selects(self) -> bool {
        self.caret != self.anchor
    }

    /// With `select`, everything on the way there is selected.
    pub fn go_to(&mut self, place: usize, select: bool) {
        self.caret = place;
        if !select {
            self.anchor = place;
        }
    }

    /// False for keys that don't move from letter to letter.
    pub fn walk(&mut self, text: &str, key: Key) -> bool {
        let (go, select) = match key {
            Key::Left => (Go::Left, false),
            Key::Right => (Go::Right, false),
            Key::Caret(go, select) => (go, select),
            Key::SelectAll => {
                *self = Self::over(0..text.len());
                return true;
            }
            _ => return false,
        };
        let part = self.range();
        let place = match go {
            // Without Shift, the selection only ends, on the side of the arrow.
            Go::Left if self.selects() && !select => part.start,
            Go::Right if self.selects() && !select => part.end,
            Go::Left => left_of(text, self.caret),
            Go::Right => right_of(text, self.caret),
            Go::WordLeft => word_left(text, self.caret),
            Go::WordRight => word_right(text, self.caret),
            Go::Top => 0,
            Go::Bottom => text.len(),
            Go::Up | Go::Down | Go::Home | Go::End => return false,
        };
        self.go_to(place, select);
        true
    }

    /// What Backspace or Delete takes away. Empty if there is nothing.
    pub fn erased(self, text: &str, key: Key) -> Range<usize> {
        match key {
            _ if self.selects() => self.range(),
            Key::Backspace(false) => left_of(text, self.caret)..self.caret,
            Key::Backspace(true) => word_left(text, self.caret)..self.caret,
            _ => self.caret..right_of(text, self.caret),
        }
    }
}

pub fn left_of(text: &str, place: usize) -> usize {
    text[..place].char_indices().next_back().map_or(0, |(i, _)| i)
}

pub fn right_of(text: &str, place: usize) -> usize {
    text[place..].chars().next().map_or(place, |c| place + c.len_utf8())
}

/// The beginning of this word, or of the one before.
fn word_left(text: &str, place: usize) -> usize {
    let word = text[..place].trim_end_matches(|c: char| !c.is_alphanumeric());
    word.trim_end_matches(char::is_alphanumeric).len()
}

/// The beginning of the next word.
fn word_right(text: &str, place: usize) -> usize {
    let rest = text[place..].trim_start_matches(char::is_alphanumeric);
    text.len() - rest.trim_start_matches(|c: char| !c.is_alphanumeric()).len()
}

/// The word at this place, or whatever is between two words.
pub fn word_at(text: &str, place: usize) -> Range<usize> {
    let next = text[place..].chars().next().or(text[..place].chars().next_back());
    let letters = next.is_some_and(char::is_alphanumeric)
        // Right behind a word still counts as the word.
        || text[..place].chars().next_back().is_some_and(char::is_alphanumeric);
    let same = |c: char| c.is_alphanumeric() == letters && c != '\n';
    let start = text[..place].trim_end_matches(same).len();
    let end = text.len() - text[place..].trim_start_matches(same).len();
    start..end
}

/// The place between two letters of `part` that is closest to `x`, which is
/// measured from the beginning of the part.
pub fn nearest(text: &str, part: Range<usize>, x: f32, size: f32, measure: &dyn Measure) -> usize {
    let mut best = (part.start, x.abs());
    let mut place = part.start;
    while place < part.end {
        place = right_of(text, place);
        let away = (measure.width(&text[part.start..place], size, false) - x).abs();
        // The letters go to the right, so from here on it only gets worse.
        if away > best.1 {
            break;
        }
        best = (place, away);
    }
    best.0
}

/// One line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Field {
    text: String,
    cursor: Cursor,
    /// The first letter in view, if the text is longer than its place.
    first: usize,
}

impl Field {
    pub fn new(text: String) -> Self {
        Self { cursor: Cursor::at(text.len()), text, first: 0 }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn selection(&self) -> Option<&str> {
        self.cursor.selects().then(|| &self.text[self.cursor.range()])
    }

    /// Takes the place of what is selected. `most` is the longest text, in
    /// letters. False if nothing was added.
    pub fn typed(&mut self, new: &str, most: usize) -> bool {
        let part = self.cursor.range();
        let kept = self.text.chars().count() - self.text[part.clone()].chars().count();
        // Something with more lines was pasted.
        let new = new.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ");
        let new = new.chars().filter(|c| !c.is_control());
        let new: String = new.take(most.saturating_sub(kept)).collect();
        if new.is_empty() {
            return false;
        }
        self.text.replace_range(part.clone(), &new);
        self.cursor = Cursor::at(part.start + new.len());
        true
    }

    /// `None` for keys that a field has no use for, and otherwise whether the
    /// text is a different one now.
    pub fn key(&mut self, key: Key) -> Option<bool> {
        let key = match key {
            Key::Home => Key::Caret(Go::Top, false),
            Key::End => Key::Caret(Go::Bottom, false),
            Key::Caret(Go::Home, select) => Key::Caret(Go::Top, select),
            Key::Caret(Go::End, select) => Key::Caret(Go::Bottom, select),
            key => key,
        };
        if matches!(key, Key::Backspace(_) | Key::Delete) {
            let part = self.cursor.erased(&self.text, key);
            self.cursor = Cursor::at(part.start);
            self.text.replace_range(part.clone(), "");
            return Some(!part.is_empty());
        }
        self.cursor.walk(&self.text, key).then_some(false)
    }

    /// `x` is measured from where the text begins. With `select`, the pointer is
    /// being dragged.
    pub fn point(&mut self, x: f32, select: bool, size: f32, measure: &dyn Measure) {
        let place = if x < 0.0 {
            // Before the first letter in view there may be more of them.
            left_of(&self.text, self.first)
        } else {
            let end = self.text.len();
            self.first + nearest(&self.text[self.first..], 0..end - self.first, x, size, measure)
        };
        self.cursor.go_to(place, select);
    }

    /// For a second click at the same place, and for a third one.
    pub fn select(&mut self, clicks: u32) {
        self.cursor = Cursor::over(match clicks {
            2 => word_at(&self.text, self.cursor.caret),
            _ => 0..self.text.len(),
        });
    }

    /// Keeps the caret in view. `room` is the width of the place.
    pub fn follow(&mut self, room: f32, size: f32, measure: &dyn Measure) {
        let width = |part: &str| measure.width(part, size, false);
        self.first = self.first.min(self.cursor.caret);
        while width(&self.text[self.first..self.cursor.caret]) > room {
            self.first = right_of(&self.text, self.first);
        }
        // After letters were deleted, there may be room for the ones before.
        while self.first > 0 {
            let before = left_of(&self.text, self.first);
            if width(&self.text[before..]) > room {
                break;
            }
            self.first = before;
        }
    }

    /// The text, or `hint` while there is none. `active` shows the caret.
    ///
    /// These parts keep their ids and are always there. A part that comes or
    /// goes would fade, and the old letters would stay visible for a moment.
    pub fn show(
        &self,
        canvas: &mut Canvas,
        id: impl Hash + Copy,
        place: DipRect,
        size: f32,
        hint: &str,
        active: bool,
    ) {
        let palette = canvas.palette;
        let first = self.first.min(self.cursor.caret);
        let shown = &self.text[first..];
        let at = |canvas: &Canvas, end: usize| {
            let part = &self.text[first..end.max(first)];
            canvas.measure.width(part, size, false).min(place.width)
        };
        let part = self.cursor.range();
        let (left, right) = (at(canvas, part.start), at(canvas, part.end));
        let height = (size * 1.6).round();
        let y = place.y + (place.height - height) / 2.0;
        if active {
            let chosen = DipRect::new(place.x + left, y, (right - left).max(1.0), height);
            canvas.fill((id, "chosen"), chosen, 4.0, palette.accent.alpha(CHOSEN));
            canvas.still(if self.cursor.selects() { 1.0 } else { 0.0 });
        }
        let (words, color) = match shown {
            "" => (hint, palette.muted),
            shown => (shown, palette.text),
        };
        canvas.text((id, "words"), place, words, size, false, Align::Left, color);
        canvas.still(1.0);
        if active {
            // Between the hint and the sign before it, or right behind a letter.
            let end = if self.is_empty() { -4.0 } else { at(canvas, self.cursor.caret) };
            let height = (size * 1.35).round();
            let y = place.y + (place.height - height) / 2.0;
            let caret = DipRect::new(place.x + end, y, 1.6, height);
            canvas.fill((id, "caret"), caret, 0.8, palette.accent);
            canvas.still(1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{DEFAULT_ACCENT, Palette};
    use crate::frame::Estimate;
    use crate::theme::Theme;

    const SIZE: f32 = 10.0;
    /// Of one letter.
    const WIDE: f32 = 5.5;

    fn field(text: &str) -> Field {
        Field::new(text.into())
    }

    #[test]
    fn letters_go_where_the_caret_is() {
        let mut f = field("helo");
        assert_eq!(f.key(Key::Left), Some(false));
        assert!(f.typed("l", 80));
        assert_eq!(f.text(), "hello");
        f.key(Key::Home);
        f.typed("Oh, ", 80);
        f.key(Key::End);
        f.typed("!", 80);
        assert_eq!(f.text(), "Oh, hello!");
        assert_eq!(f.key(Key::Backspace(false)), Some(true));
        f.key(Key::Home);
        assert_eq!(f.key(Key::Backspace(false)), Some(false));
        assert_eq!(f.key(Key::Delete), Some(true));
        assert_eq!(f.text(), "h, hello");
        assert_eq!(f.key(Key::Up), None);
        assert_eq!(f.key(Key::Enter), None);
    }

    #[test]
    fn everything_can_be_selected_and_replaced() {
        let mut f = field("some words");
        assert_eq!(f.selection(), None);
        f.key(Key::SelectAll);
        assert_eq!(f.selection(), Some("some words"));
        f.typed("x", 80);
        assert_eq!(f.text(), "x");
        f.key(Key::SelectAll);
        assert_eq!(f.key(Key::Backspace(false)), Some(true));
        assert!(f.is_empty());
        // Nothing to select in an empty field.
        f.key(Key::SelectAll);
        assert_eq!(f.selection(), None);
        assert_eq!(f.key(Key::Delete), Some(false));
    }

    #[test]
    fn shift_selects_and_an_arrow_alone_ends_it() {
        let mut f = field("one two three");
        f.key(Key::Caret(Go::WordLeft, true));
        assert_eq!(f.selection(), Some("three"));
        f.key(Key::Caret(Go::WordLeft, true));
        assert_eq!(f.selection(), Some("two three"));
        f.key(Key::Caret(Go::Right, true));
        assert_eq!(f.selection(), Some("wo three"));
        f.key(Key::Left);
        assert_eq!((f.selection(), f.cursor.caret), (None, 5));
        f.key(Key::Caret(Go::End, true));
        assert_eq!(f.selection(), Some("wo three"));
        f.key(Key::Right);
        assert_eq!((f.selection(), f.cursor.caret), (None, 13));
        f.key(Key::Caret(Go::Home, true));
        assert_eq!(f.selection(), Some("one two three"));
        f.key(Key::Home);
        f.key(Key::Caret(Go::WordRight, false));
        assert_eq!(f.cursor.caret, 4);
        f.key(Key::End);
        f.key(Key::Backspace(true));
        assert_eq!(f.text(), "one two ");
        f.key(Key::Backspace(true));
        assert_eq!(f.text(), "one ");
    }

    #[test]
    fn the_pointer_puts_the_caret_and_drags_a_selection() {
        let mut f = field("one two three");
        f.point(3.0 * WIDE + 1.0, false, SIZE, &Estimate);
        assert_eq!((f.cursor.caret, f.selection()), (3, None));
        f.point(7.0 * WIDE - 1.0, true, SIZE, &Estimate);
        assert_eq!(f.selection(), Some(" two"));
        // To the left of where it began.
        f.point(-20.0, true, SIZE, &Estimate);
        assert_eq!(f.selection(), Some("one"));
        f.point(900.0, true, SIZE, &Estimate);
        assert_eq!(f.selection(), Some(" two three"));
        f.point(5.0 * WIDE, false, SIZE, &Estimate);
        f.select(2);
        assert_eq!(f.selection(), Some("two"));
        f.select(3);
        assert_eq!(f.selection(), Some("one two three"));
        assert_eq!(word_at("one, two", 3), 0..3);
        assert_eq!(word_at("one,  two", 5), 3..6);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn the_caret_stays_in_view() {
        let mut f = field("");
        let room = 10.0 * WIDE;
        for letter in "abcdefghijklmnopqrst".chars() {
            f.typed(&letter.to_string(), 80);
            f.follow(room, SIZE, &Estimate);
        }
        assert_eq!(f.first, 10);
        // Going back moves the view only at its edge.
        for _ in 0..5 {
            f.key(Key::Left);
            f.follow(room, SIZE, &Estimate);
        }
        assert_eq!(f.first, 10);
        // Dragging over the left edge reaches the letters before it.
        f.point(-5.0, true, SIZE, &Estimate);
        f.follow(room, SIZE, &Estimate);
        assert_eq!((f.first, f.selection()), (9, Some("jklmno")));
        f.key(Key::Home);
        f.follow(room, SIZE, &Estimate);
        assert_eq!(f.first, 0);
        f.key(Key::End);
        f.follow(room, SIZE, &Estimate);
        // Deleting pulls the letters back in from the left.
        for _ in 0..15 {
            f.key(Key::Backspace(false));
            f.follow(room, SIZE, &Estimate);
        }
        assert_eq!((f.text(), f.first), ("abcde", 0));
    }

    #[test]
    fn letters_of_all_sizes_and_pasted_lines_are_fine() {
        let mut f = field("añ😀z");
        for key in [Key::Left, Key::Left, Key::Backspace(false), Key::Delete] {
            f.key(key);
            assert!(f.text.is_char_boundary(f.cursor.caret));
        }
        assert_eq!(f.text(), "az");
        f.point(WIDE, false, SIZE, &Estimate);
        f.typed("1\r\n2\t3\u{7}", 80);
        assert_eq!(f.text(), "a1 2 3z");
        // What is replaced makes room for the new text.
        f.key(Key::SelectAll);
        f.typed("123456", 5);
        assert_eq!(f.text(), "12345");
        assert!(!f.typed("6", 5));
        assert!(!f.typed("\u{1}", 80));
    }

    #[test]
    fn selected_text_can_be_read_in_every_theme() {
        for theme in Theme::ALL {
            let p: Palette = theme.palette(true, None, DEFAULT_ACCENT);
            for glass in [p.base, p.low] {
                let back = p.accent.alpha(CHOSEN).over(p.lift.over(glass));
                let ratio = p.text.contrast(back);
                assert!(ratio >= 4.5, "{theme:?}: {ratio}");
            }
        }
    }
}
