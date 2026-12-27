//! Round buttons over the ones that Windows or a program draws on its window.
//!
//! They are only painted on top. Nothing in the other program changes, so when
//! this app ends, the original buttons are simply there again.

use crate::bar::glass;
use crate::color::{Color, Palette};
use crate::frame::{Content, Node, NodeId};
use crate::glyph::Glyph;
use crate::layout::DipRect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Minimize,
    /// Larger, or smaller again.
    Size,
    Close,
}

/// What a window lets the user do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Can {
    pub minimize: bool,
    pub maximize: bool,
}

pub struct Titles {
    pub rect: DipRect,
    buttons: Vec<(Button, DipRect)>,
}

impl Titles {
    /// `place` is where the real buttons are.
    pub fn new(place: DipRect, can: Can) -> Self {
        // A maximized window begins above the screen.
        let top = place.y.max(0.0);
        let height = (place.y + place.height - top - 2.0).clamp(20.0, 36.0);
        let rect = DipRect::new(place.x, top, place.width, height);
        let all =
            [(Button::Minimize, can.minimize), (Button::Size, can.maximize), (Button::Close, true)];
        let shown: Vec<_> = all.into_iter().filter(|(_, on)| *on).map(|(b, _)| b).collect();
        let width = rect.width / shown.len() as f32;
        let slot = |(index, button)| {
            (button, DipRect::new(rect.x + index as f32 * width, rect.y, width, rect.height))
        };
        Self { rect, buttons: shown.into_iter().enumerate().map(slot).collect() }
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<Button> {
        self.buttons.iter().find(|(_, r)| r.contains(x, y)).map(|(b, _)| *b)
    }

    #[cfg(test)]
    pub fn rect_of(&self, button: Button) -> Option<DipRect> {
        self.buttons.iter().find(|(b, _)| *b == button).map(|(_, r)| *r)
    }

    pub fn nodes(
        &self,
        window: isize,
        palette: &Palette,
        maximized: bool,
        over: Option<Button>,
        pressed: bool,
    ) -> Vec<Node> {
        // New names in a new place, or the buttons would fly from one window to
        // the next.
        let place = (window, self.rect.x as i32, self.rect.y as i32);
        // Nearly solid, or the buttons below would shine through.
        let back = Content::Glass(glass(palette, 0.97, self.rect.height / 2.0));
        let mut out = vec![Node::new(NodeId::of(("titles", place)), self.rect, back)];
        for (button, slot) in &self.buttons {
            let size = (self.rect.height - 8.0).min(24.0);
            let round = slot.centered(size, size);
            let hovered = over == Some(*button);
            let glyph = match button {
                Button::Minimize => Glyph::Minus,
                Button::Size if maximized => Glyph::Shrink,
                Button::Size => Glyph::Grow,
                Button::Close => Glyph::Cross,
            };
            let (fill, color) = match (hovered, button) {
                (false, _) => (palette.lift, palette.text),
                (true, Button::Close) => (Color::rgb(0xC93C37), Color::rgb(0xFFFFFF)),
                (true, _) => (palette.accent, palette.on_accent),
            };
            let scale = if hovered && pressed { 0.9 } else { 1.0 };
            let fill = Content::Fill { radius: size / 2.0, color: fill };
            let id = NodeId::of(("title", place, button));
            out.push(Node { scale, ..Node::new(id, round, fill) });
            let sign = round.centered(size * 0.72, size * 0.72);
            let id = NodeId::of(("title sign", place, button));
            out.push(Node { scale, ..Node::new(id, sign, Content::Glyph { glyph, color }) });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Can = Can { minimize: true, maximize: true };

    #[test]
    fn there_is_a_button_for_everything_the_window_can_do() {
        let place = DipRect::new(1000.0, 60.0, 138.0, 32.0);
        let titles = Titles::new(place, ALL);
        assert_eq!(titles.button_at(1010.0, 70.0), Some(Button::Minimize));
        assert_eq!(titles.button_at(1070.0, 70.0), Some(Button::Size));
        assert_eq!(titles.button_at(1130.0, 70.0), Some(Button::Close));
        assert_eq!(titles.button_at(1130.0, 100.0), None);
        let dialog = Titles::new(place, Can::default());
        assert_eq!(dialog.button_at(1010.0, 70.0), Some(Button::Close));
        assert_eq!(dialog.rect_of(Button::Size), None);
    }

    #[test]
    fn a_maximized_window_begins_above_the_screen() {
        let titles = Titles::new(DipRect::new(1390.0, -7.0, 138.0, 36.0), ALL);
        assert_eq!(titles.rect.y, 0.0);
        assert!(titles.rect.y + titles.rect.height <= 29.0);
    }
}
