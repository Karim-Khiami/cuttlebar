//! A toolkit for panels. A panel adds its parts one by one, and each part knows
//! how it looks and what a click on it means.

use std::hash::Hash;

use crate::bar::glass;
use crate::color::{Color, Palette};
use crate::frame::{Align, Content, ImageId, Measure, Node, NodeId};
use crate::glyph::Glyph;
use crate::layout::DipRect;
use crate::quick::Page;
use crate::search::Session;
use crate::settings::Group;

/// Everything that can be clicked in a panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Hit {
    PlayPause,
    NextSong,
    PreviousSong,
    /// Where the song is.
    Position,
    Volume,
    Mute,
    /// Minutes.
    StartTimer(u32),
    PauseTimer,
    StopTimer,
    /// Months to go forward, or back if negative.
    Month(i32),
    ThisMonth,
    /// An app in a folder on the bar.
    App(u64),
    /// An app or a match in Start, by its place in the list.
    Entry(usize),
    /// These act on the selected entry.
    Open,
    Admin,
    Pin,
    Show,
    /// Empties the search field or the note.
    Clear,
    /// Text that is being edited, in Start or in the note.
    Text,
    Power,
    Session(Session),
    Yes,
    No,
    /// A window's tile, and the cross on it.
    Window(isize),
    CloseWindow(isize),
    /// Quick settings: another page, and what is on the pages.
    Page(Page),
    Wifi,
    Bluetooth,
    Quiet,
    /// The screen stays on.
    Awake,
    NextTheme,
    Brightness,
    Network(usize),
    AppVolume(usize),
    AppMute(usize),
    /// A program in the background.
    Program(usize),
    EndProgram(usize),
    /// A page of the Windows settings.
    Setting(&'static str),
    /// Cuttlebar's own settings.
    Setup,
    /// The settings window: a page, and the controls by the name of the setting.
    Group(Group),
    Flip(&'static str),
    Choose(&'static str, usize),
    StepBy(&'static str, i32),
    Color(&'static str, Option<u32>),
    Field(&'static str),
    SettingsFile,
    Licences,
    Close,
    /// What was copied: the list, a text in it, and the cross on it.
    Clips,
    Clip(usize),
    ForgetClip(usize),
    ForgetClips,
    News(u32),
    Dismiss(u32),
    DismissAll,
}

impl Hit {
    /// Has a caret, and letters that can be selected.
    pub fn is_text(&self) -> bool {
        matches!(self, Self::Text | Self::Field(_))
    }

    /// Follows the pointer while the button is down.
    pub fn is_slider(&self) -> bool {
        matches!(self, Self::Position | Self::Volume | Self::Brightness | Self::AppVolume(_))
    }
}

/// What the pointer does in the open panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Touch {
    pub over: Option<Hit>,
    pub held: Option<Hit>,
}

pub struct Canvas<'a> {
    pub palette: &'a Palette,
    pub measure: &'a dyn Measure,
    pub rect: DipRect,
    /// Keeps the ids of different panels apart.
    name: &'static str,
    touch: Touch,
    pub nodes: Vec<Node>,
    hits: Vec<(DipRect, Hit)>,
    /// Live pictures of other windows.
    pub live: Vec<Live>,
}

/// Where the live picture of a window goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Live {
    pub window: isize,
    pub rect: DipRect,
}

impl<'a> Canvas<'a> {
    /// The panel's glass grows out of `from`.
    pub fn new(
        name: &'static str,
        rect: DipRect,
        from: Option<DipRect>,
        palette: &'a Palette,
        measure: &'a dyn Measure,
        touch: Touch,
    ) -> Self {
        let back = Content::Glass(glass(palette, 0.88, 26.0));
        let back = Node { from, ..Node::new(NodeId::of(name), rect, back) };
        let (hits, live) = (Vec::new(), Vec::new());
        Self { palette, measure, rect, name, touch, nodes: vec![back], hits, live }
    }

    /// A place inside, measured from the panel's upper left corner.
    pub fn at(&self, x: f32, y: f32, width: f32, height: f32) -> DipRect {
        DipRect::new(self.rect.x + x, self.rect.y + y, width, height)
    }

    #[cfg(test)]
    pub fn all_hits(&self) -> impl Iterator<Item = &Hit> {
        self.hits.iter().map(|(_, hit)| hit)
    }

    pub fn place_of(&self, hit: &Hit) -> Option<DipRect> {
        self.hits.iter().find(|(_, h)| h == hit).map(|(rect, _)| *rect)
    }

    /// The topmost thing at this place.
    pub fn hit_at(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, hit)| hit)
    }

    /// How far along a slider `x` is, from 0 to 1.
    pub fn value_at(&self, hit: &Hit, x: f32) -> Option<f32> {
        let (r, _) = self.hits.iter().find(|(_, h)| h == hit)?;
        Some(((x - r.x) / r.width).clamp(0.0, 1.0))
    }

    pub fn is_over(&self, hit: &Hit) -> bool {
        self.touch.over.as_ref() == Some(hit)
    }

    fn is_held(&self, hit: &Hit) -> bool {
        self.touch.held.as_ref() == Some(hit)
    }

    pub fn add(&mut self, id: impl Hash, rect: DipRect, content: Content) {
        self.nodes.push(Node::new(NodeId::of((self.name, id)), rect, content));
    }

    /// What was added last doesn't travel or fade when it changes.
    pub fn still(&mut self, opacity: f32) {
        if let Some(node) = self.nodes.last_mut() {
            (node.still, node.opacity) = (true, opacity);
        }
    }

    pub fn fill(&mut self, id: impl Hash, rect: DipRect, radius: f32, color: Color) {
        self.add(id, rect, Content::Fill { radius, color });
    }

    #[expect(clippy::too_many_arguments, reason = "each one is a plain property of the text")]
    pub fn text(
        &mut self,
        id: impl Hash,
        rect: DipRect,
        text: &str,
        size: f32,
        bold: bool,
        align: Align,
        color: Color,
    ) {
        self.add(id, rect, Content::Text { text: text.into(), size, bold, align, color });
    }

    /// Text over several lines. `rect` is the place of the first one. What
    /// doesn't fit into the last line is cut off there.
    pub fn paragraph(
        &mut self,
        id: impl Hash,
        rect: DipRect,
        text: &str,
        size: f32,
        lines: usize,
        color: Color,
    ) {
        let mut rest = text;
        for line in 0..lines {
            let mut end = 0;
            if line + 1 < lines {
                for (place, _) in rest.match_indices(' ').chain([(rest.len(), "")]) {
                    if self.measure.width(&rest[..place], size, false) > rect.width {
                        break;
                    }
                    end = place;
                }
            }
            // The last line takes the rest, and so does one with a long word.
            let end = if end == 0 { rest.len() } else { end };
            let place = DipRect { y: rect.y + line as f32 * rect.height, ..rect };
            self.text((&id, line), place, &rest[..end], size, false, Align::Left, color);
            rest = rest[end..].trim_start();
            if rest.is_empty() {
                break;
            }
        }
    }

    pub fn glyph(&mut self, id: impl Hash, rect: DipRect, glyph: Glyph, color: Color) {
        self.add(id, rect, Content::Glyph { glyph, color });
    }

    pub fn cover(&mut self, id: impl Hash, rect: DipRect, image: ImageId, radius: f32) {
        self.add(id, rect, Content::Cover { image, radius });
    }

    pub fn live(&mut self, window: isize, rect: DipRect) {
        self.live.push(Live { window, rect });
    }

    pub fn hit(&mut self, rect: DipRect, hit: Hit) {
        self.hits.push((rect, hit));
    }

    /// A round button with a symbol. `None` shows it as not available.
    pub fn button(&mut self, hit: Hit, rect: DipRect, glyph: Glyph, available: bool) {
        let size = rect.width.min(rect.height);
        let scale = if self.is_held(&hit) { 0.9 } else { 1.0 };
        if available && self.is_over(&hit) {
            self.fill((&hit, "light"), rect, size / 2.0, self.palette.lift);
        }
        let color = if available { self.palette.text } else { self.palette.text.alpha(0.3) };
        let inner = rect.centered(size * 0.62, size * 0.62);
        self.glyph((&hit, "glyph"), inner, glyph, color);
        if let Some(node) = self.nodes.last_mut() {
            node.scale = scale;
        }
        if available {
            self.hit(rect, hit);
        }
    }

    /// A button with a word. The main one has the accent color.
    pub fn chip(&mut self, hit: Hit, rect: DipRect, label: &str, main: bool) {
        let palette = self.palette;
        let (mut fill, color) = match main {
            true => (palette.accent, palette.on_accent),
            false => (palette.lift, palette.text),
        };
        if self.is_over(&hit) {
            fill = palette.text.alpha(0.18).over(fill).alpha(fill.a.max(0.24));
        }
        self.fill((&hit, "chip"), rect, rect.height / 2.0, fill);
        self.text((&hit, "word"), rect, label, 12.5, true, Align::Center, color);
        self.hit(rect, hit);
    }

    /// Something that is on or off.
    pub fn switch(&mut self, hit: Hit, rect: DipRect, on: bool) {
        let palette = self.palette;
        let radius = rect.height / 2.0;
        let back = if on { palette.accent } else { palette.text.alpha(0.2) };
        self.fill((&hit, "track"), rect, radius, back);
        let size = rect.height - if self.is_over(&hit) { 5.0 } else { 7.0 };
        let left = if on { rect.x + rect.width - radius } else { rect.x + radius };
        let middle = rect.y + radius;
        let knob = DipRect::new(left - size / 2.0, middle - size / 2.0, size, size);
        let color = if on { palette.on_accent } else { palette.text };
        self.fill((&hit, "knob"), knob, size / 2.0, color);
        self.hit(rect, hit);
    }

    /// `rect` is the part that reacts. The line in its middle is thinner.
    pub fn slider(&mut self, hit: Hit, rect: DipRect, value: f32, available: bool) {
        let palette = self.palette;
        let active = available && (self.is_over(&hit) || self.is_held(&hit));
        let height = if active { 6.0 } else { 4.0 };
        let line = rect.centered(rect.width, height);
        self.fill((&hit, "line"), line, height / 2.0, palette.text.alpha(0.18));
        let width = (line.width * value.clamp(0.0, 1.0)).max(height);
        let done = DipRect { width, ..line };
        self.fill((&hit, "done"), done, height / 2.0, palette.accent);
        if active {
            let knob = DipRect::new(line.x + width - 7.0, rect.y, 14.0, rect.height);
            let knob = knob.centered(14.0, 14.0);
            self.fill((&hit, "knob"), knob, 7.0, palette.text);
        }
        if available {
            self.hit(rect, hit);
        }
    }
}
