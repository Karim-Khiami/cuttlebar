//! The last texts that were copied. They stay in memory and are gone when the
//! app ends.

use crate::canvas::{Canvas, Hit};
use crate::frame::Align;
use crate::glyph::Glyph;
use crate::layout::DipRect;

pub const WIDTH: f32 = 372.0;
const MOST: usize = 40;
/// Longer ones are rarely wanted again, and they would cost memory.
const LONGEST: usize = 100_000;
const HEAD: f32 = 54.0;
const ROW: f32 = 52.0;
const ROWS: usize = 8;

#[derive(Debug, Default)]
pub struct Clips {
    /// The newest one first.
    list: Vec<String>,
    top: usize,
}

impl Clips {
    pub fn add(&mut self, text: String) {
        if text.trim().is_empty() || text.len() > LONGEST {
            return;
        }
        // Copied again, it moves to the front.
        self.list.retain(|t| *t != text);
        self.list.insert(0, text);
        self.list.truncate(MOST);
    }

    pub fn forget_all(&mut self) {
        (self.list, self.top) = (Vec::new(), 0);
    }

    pub fn forget(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
        }
        self.scroll(0);
    }

    pub fn get(&self, index: usize) -> Option<&String> {
        self.list.get(index)
    }

    pub fn opened(&mut self) {
        self.top = 0;
    }

    pub fn scroll(&mut self, rows: i32) -> bool {
        let last = self.list.len().saturating_sub(ROWS);
        let top = self.top.saturating_add_signed(-rows as isize).min(last);
        std::mem::replace(&mut self.top, top) != top
    }

    pub fn size(&self) -> (f32, f32) {
        (WIDTH, HEAD + self.list.len().clamp(1, ROWS) as f32 * ROW + 10.0)
    }

    pub fn panel(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        let title = canvas.at(20.0, 12.0, 220.0, 32.0);
        canvas.text("title", title, "Copied", 15.0, true, Align::Left, palette.text);
        if self.list.is_empty() {
            let place = canvas.at(20.0, HEAD, WIDTH - 40.0, ROW);
            let text = "Texts that you copy appear here";
            canvas.text("nothing", place, text, 12.5, false, Align::Left, palette.muted);
            return;
        }
        let clear = canvas.at(WIDTH - 86.0, 13.0, 70.0, 28.0);
        canvas.chip(Hit::ForgetClips, clear, "Clear", false);
        for (row, (index, text)) in
            self.list.iter().enumerate().skip(self.top).take(ROWS).enumerate()
        {
            let place = canvas.at(12.0, HEAD + row as f32 * ROW, WIDTH - 24.0, ROW - 4.0);
            let (hit, cross) = (Hit::Clip(index), Hit::ForgetClip(index));
            let over = canvas.is_over(&hit) || canvas.is_over(&cross);
            let lift = palette.lift;
            let back = if over { lift } else { lift.alpha(lift.a * 0.55) };
            canvas.fill((index, "back"), place, 12.0, back);
            canvas.hit(place, hit);
            let room = place.width - 28.0 - if over { 24.0 } else { 0.0 };
            // The beginning is enough to find it again.
            let start: String = text.trim_start().chars().take(240).collect();
            let start = start.split_whitespace().collect::<Vec<_>>().join(" ");
            let words = DipRect::new(place.x + 14.0, place.y + 7.0, room, 17.0);
            canvas.paragraph((index, "text"), words, &start, 12.5, 2, palette.text);
            if over {
                let place = DipRect::new(place.x + place.width - 34.0, place.y + 10.0, 28.0, 28.0);
                canvas.button(cross, place, Glyph::Cross, true);
            }
        }
        if self.list.len() > ROWS {
            let whole = ROWS as f32 * ROW - 4.0;
            let count = self.list.len() as f32;
            let y = HEAD + whole * self.top as f32 / count;
            let bar = canvas.at(WIDTH - 7.0, y, 4.0, whole * ROWS as f32 / count);
            canvas.fill("scroll bar", bar, 2.0, palette.text.alpha(0.22));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_each_text_once_and_does_not_grow_forever() {
        let mut clips = Clips::default();
        for n in 0..60 {
            clips.add(format!("text {n}"));
        }
        clips.add("text 30".into());
        clips.add("  \n".into());
        clips.add("x".repeat(LONGEST + 1));
        assert_eq!(clips.list.len(), MOST);
        assert_eq!(clips.get(0).unwrap(), "text 30");
        assert_eq!(clips.get(1).unwrap(), "text 59");
        assert!(clips.scroll(-100));
        assert_eq!(clips.top, MOST - ROWS);
        clips.forget(0);
        assert_eq!((clips.list.len(), clips.top), (MOST - 1, MOST - 1 - ROWS));
        clips.forget_all();
        assert_eq!(clips.size().1, HEAD + ROW + 10.0);
    }
}
