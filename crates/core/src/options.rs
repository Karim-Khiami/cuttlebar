//! The settings window. It is made from the list in `settings.rs`, so every
//! setting appears here by itself.

use crate::canvas::{Canvas, Hit};
use crate::color::Color;
use crate::field::Field;
use crate::frame::{Align, Content, Measure};
use crate::glyph::Glyph;
use crate::keyboard::Key;
use crate::layout::DipRect;
use crate::settings::{Group, ITEMS, Item, Kind, Settings};
use crate::style::{Style, StyleName};
use crate::theme::Theme;

pub const PANEL: (f32, f32) = (780.0, 548.0);
/// Where the rows begin, right of the list of groups.
const LEFT: f32 = 178.0;
const TOP: f32 = 62.0;
const ROW: f32 = 66.0;
const ROWS: usize = 7;
/// Room for the control at the end of a row.
const CONTROL: f32 = 214.0;
const EDGE: f32 = 22.0;
/// Where the text in a field is, and its size.
const TEXT: f32 = PANEL.0 - EDGE - CONTROL + 11.0;
const ROOM: f32 = CONTROL - 24.0;
const SIZE: f32 = 12.5;
const LONGEST: usize = 400;

/// The first one takes the color of the wallpaper.
const COLORS: [Option<u32>; 7] = [
    None,
    Some(0x5BB8B0),
    Some(0x4C8DFF),
    Some(0xA77BFF),
    Some(0xF26D8D),
    Some(0xF29A45),
    Some(0x7CBF6B),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    Stay,
    Change(&'static str, toml::Value),
    Close,
}

#[derive(Debug, Default)]
pub struct Options {
    group: Option<Group>,
    top: usize,
    /// The text field with the caret, and what it holds.
    field: Option<(&'static str, Field)>,
}

impl Options {
    pub fn opened(&mut self) {
        (self.top, self.field) = (0, None);
    }

    fn group(&self) -> Group {
        self.group.unwrap_or(Group::Look)
    }

    fn items(&self) -> Vec<&'static Item> {
        ITEMS.iter().filter(|i| i.group == self.group()).collect()
    }

    pub fn scroll(&mut self, rows: i32) -> bool {
        let last = self.items().len().saturating_sub(ROWS);
        let top = self.top.saturating_add_signed(-rows as isize).min(last);
        std::mem::replace(&mut self.top, top) != top
    }

    /// Call this before `act`. A click elsewhere keeps what was typed.
    pub fn leave_field(&mut self, hit: &Hit) -> Wish {
        match (&self.field, hit) {
            (Some((key, _)), Hit::Field(other)) if key == other => Wish::Stay,
            _ => self.finish(),
        }
    }

    pub fn act(&mut self, hit: &Hit, settings: &Settings) -> Wish {
        let now = |key: &str| settings.get(key);
        match hit {
            Hit::Group(group) => (self.group, self.top) = (Some(*group), 0),
            Hit::Field(key) if self.field.is_none() => {
                self.field = Some((key, Field::new(text_of(now(key)))));
            }
            Hit::Close => return Wish::Close,
            Hit::Flip(key) => {
                let on = now(key).and_then(|v| v.as_bool()).unwrap_or(false);
                return Wish::Change(key, (!on).into());
            }
            Hit::Choose(key, index) => {
                let value = match item(key).map(|i| i.kind) {
                    Some(Kind::Choice(all)) => all.get(*index).map(|(value, _)| *value),
                    Some(Kind::Theme) => Theme::ALL.get(*index).map(|t| t.key()),
                    Some(Kind::Style) => Style::ALL.get(*index).map(|s| s.key()),
                    _ => None,
                };
                if let Some(value) = value {
                    return Wish::Change(key, value.into());
                }
            }
            Hit::StepBy(key, steps) => {
                if let (Some(Kind::Number { least, most, step, .. }), Some(value)) =
                    (item(key).map(|i| i.kind), now(key).and_then(|v| v.as_integer()))
                {
                    let next = value + i64::from(*steps) * i64::from(step);
                    let next = next.clamp(least.into(), most.into());
                    return Wish::Change(key, next.into());
                }
            }
            Hit::Color(key, color) => {
                let name = color.map_or("wallpaper".into(), |c| format!("#{c:06X}"));
                return Wish::Change(key, name.into());
            }
            _ => {}
        }
        Wish::Stay
    }

    /// Takes the text out of the field.
    fn finish(&mut self) -> Wish {
        let Some((key, text)) = self.field.take() else { return Wish::Stay };
        let text = text.text().trim();
        let value = match item(key).map(|i| i.kind) {
            Some(Kind::List) => {
                let names = text.split(',').map(str::trim).filter(|n| !n.is_empty());
                toml::Value::Array(names.map(Into::into).collect())
            }
            _ => text.into(),
        };
        Wish::Change(key, value)
    }

    pub fn typed(&mut self, new: &str) -> Wish {
        if let Some((_, text)) = &mut self.field {
            text.typed(new, LONGEST);
        }
        Wish::Stay
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.field.as_ref()?.1.selection()
    }

    /// The pointer is on the field with the caret. `x` is measured from the
    /// panel's left edge.
    pub fn point(&mut self, x: f32, select: bool, measure: &dyn Measure) {
        if let Some((_, text)) = &mut self.field {
            text.point(x - TEXT, select, SIZE, measure);
        }
    }

    pub fn select_text(&mut self, clicks: u32) {
        if let Some((_, text)) = &mut self.field {
            text.select(clicks);
        }
    }

    /// After every change of the text or the caret.
    pub fn follow(&mut self, measure: &dyn Measure) {
        if let Some((_, text)) = &mut self.field {
            text.follow(ROOM, SIZE, measure);
        }
    }

    pub fn key(&mut self, key: Key) -> Wish {
        match (key, &mut self.field) {
            (Key::Enter, Some(_)) => return self.finish(),
            (Key::Escape, Some(_)) => self.field = None,
            (Key::Escape, None) => return Wish::Close,
            (key, Some((_, text))) => drop(text.key(key)),
            (Key::PageUp, None) => drop(self.scroll(ROWS as i32)),
            (Key::PageDown, None) => drop(self.scroll(-(ROWS as i32))),
            (Key::Up | Key::Down, None) => {
                let groups = Group::ALL;
                let now = groups.iter().position(|g| *g == self.group()).unwrap_or(0);
                let next = if key == Key::Up { now.saturating_sub(1) } else { now + 1 };
                if let Some(group) = groups.get(next) {
                    (self.group, self.top) = (Some(*group), 0);
                }
            }
            _ => {}
        }
        Wish::Stay
    }

    pub fn panel(&self, canvas: &mut Canvas, settings: &Settings) {
        let palette = canvas.palette;
        let title = canvas.at(EDGE, 20.0, 130.0, 26.0);
        canvas.text("title", title, "Settings", 17.0, true, Align::Left, palette.text);
        for (index, group) in Group::ALL.into_iter().enumerate() {
            let place = canvas.at(12.0, TOP + index as f32 * 40.0, LEFT - 34.0, 36.0);
            let hit = Hit::Group(group);
            let chosen = group == self.group();
            if chosen || canvas.is_over(&hit) {
                canvas.fill((index, "light"), place, 12.0, palette.lift);
            }
            let words = DipRect { x: place.x + 12.0, width: place.width - 16.0, ..place };
            let name = group.name();
            canvas.text(("group", name), words, name, 13.5, chosen, Align::Left, palette.text);
            canvas.hit(place, hit);
        }
        let line = canvas.at(LEFT - 11.0, 22.0, 1.0, PANEL.1 - 44.0);
        canvas.fill("line", line, 0.5, palette.text.alpha(0.12));
        let file = canvas.at(14.0, PANEL.1 - 50.0, LEFT - 40.0, 32.0);
        canvas.chip(Hit::SettingsFile, file, "Open the file", false);
        let about = canvas.at(14.0, PANEL.1 - 78.0, LEFT - 40.0, 20.0);
        let over = canvas.is_over(&Hit::Licences);
        let color = if over { palette.text } else { palette.muted };
        let words = concat!("Version ", env!("CARGO_PKG_VERSION"), ", licences");
        canvas.text("about", about, words, 11.5, over, Align::Center, color);
        canvas.hit(about, Hit::Licences);
        let cross = canvas.at(PANEL.0 - 48.0, 14.0, 34.0, 34.0);
        canvas.button(Hit::Close, cross, Glyph::Cross, true);

        let name = self.group().name();
        let place = canvas.at(LEFT + 8.0, 20.0, 300.0, 26.0);
        canvas.text(("page", name), place, name, 15.0, true, Align::Left, palette.muted);
        let items = self.items();
        for (row, item) in items.iter().skip(self.top).take(ROWS).enumerate() {
            let y = TOP + row as f32 * ROW;
            if row > 0 {
                let line = canvas.at(LEFT + 8.0, y - 1.0, PANEL.0 - LEFT - EDGE - 8.0, 1.0);
                canvas.fill((item.key, "line"), line, 0.5, palette.text.alpha(0.07));
            }
            let wide = control_width(item.kind, canvas.measure);
            let room = PANEL.0 - LEFT - 8.0 - EDGE - wide - 16.0;
            let title = canvas.at(LEFT + 8.0, y + 8.0, room, 19.0);
            let id = (item.key, "title");
            canvas.text(id, title, item.title, 13.5, true, Align::Left, palette.text);
            let help = canvas.at(LEFT + 8.0, y + 27.0, room, 16.0);
            canvas.paragraph((item.key, "help"), help, item.help, 11.5, 2, palette.muted);
            let control = canvas.at(PANEL.0 - EDGE - CONTROL, y + 17.0, CONTROL, 32.0);
            self.control(canvas, item, settings, control);
        }
        if items.len() > ROWS {
            let whole = ROWS as f32 * ROW;
            let y = TOP + whole * self.top as f32 / items.len() as f32;
            let bar = canvas.at(PANEL.0 - 9.0, y, 4.0, whole * ROWS as f32 / items.len() as f32);
            canvas.fill("scroll bar", bar, 2.0, palette.text.alpha(0.22));
        }
    }

    fn control(&self, canvas: &mut Canvas, item: &Item, settings: &Settings, place: DipRect) {
        let palette = canvas.palette;
        let value = settings.get(item.key);
        let right = place.x + place.width;
        let key = item.key;
        match item.kind {
            Kind::Switch => {
                let on = value.and_then(|v| v.as_bool()).unwrap_or(false);
                let place = DipRect::new(right - 44.0, place.y + 4.0, 44.0, 24.0);
                canvas.switch(Hit::Flip(key), place, on);
            }
            Kind::Choice(all) => {
                let now = value.as_ref().and_then(|v| v.as_str()).unwrap_or_default();
                let mut x = right - control_width(item.kind, canvas.measure);
                for (index, (name, word)) in all.iter().enumerate() {
                    let width = chip_width(word, canvas.measure);
                    let chip = DipRect { x, width, ..place };
                    canvas.chip(Hit::Choose(key, index), chip, word, *name == now);
                    x += width + 6.0;
                }
            }
            Kind::Number { unit, .. } => {
                let number = value.and_then(|v| v.as_integer()).unwrap_or(0);
                let more = DipRect::new(right - 32.0, place.y, 32.0, 32.0);
                let less = DipRect::new(right - 128.0, place.y, 32.0, 32.0);
                canvas.button(Hit::StepBy(key, -1), less, Glyph::Minus, true);
                canvas.button(Hit::StepBy(key, 1), more, Glyph::Plus, true);
                let middle = DipRect::new(right - 96.0, place.y, 64.0, 32.0);
                let text = format!("{number}{unit}");
                canvas.text((key, "value"), middle, &text, 13.5, true, Align::Center, palette.text);
            }
            Kind::Style => {
                let left = right - control_width(item.kind, canvas.measure);
                let mut shown = settings.style;
                for (index, style) in Style::ALL.into_iter().enumerate() {
                    let hit = Hit::Choose(key, index);
                    let x = left + index as f32 * (SAMPLE.0 + 6.0);
                    let place = DipRect::new(x, place.y - 11.0, SAMPLE.0, SAMPLE.1);
                    let over = canvas.is_over(&hit);
                    if over {
                        shown = style;
                    }
                    let back = palette.lift.alpha(palette.lift.a * if over { 1.6 } else { 1.0 });
                    canvas.fill((key, index), place, 7.0, back);
                    sample(canvas, style, place);
                    if style == settings.style {
                        let ring = Content::Ring { radius: 9.0, width: 1.5, color: palette.text };
                        let around = place.centered(SAMPLE.0 + 5.0, SAMPLE.1 + 5.0);
                        canvas.add((key, "ring"), around, ring);
                    }
                    canvas.hit(place, hit);
                }
                let below = DipRect { y: place.y + 21.0, height: 16.0, ..place };
                let name = shown.name();
                canvas.text((key, name), below, name, 11.5, true, Align::Right, palette.muted);
            }
            Kind::Theme => {
                let step = 26.5;
                let left = right - step * Theme::ALL.len() as f32 + step - 24.0;
                let mut shown = settings.theme;
                for (index, theme) in Theme::ALL.into_iter().enumerate() {
                    let hit = Hit::Choose(key, index);
                    let place = DipRect::new(left + index as f32 * step, place.y - 8.0, 24.0, 24.0);
                    if canvas.is_over(&hit) {
                        shown = theme;
                    }
                    let size = if canvas.is_over(&hit) { 23.0 } else { 20.0 };
                    let round = place.centered(size, size);
                    if theme == Theme::Auto {
                        canvas.fill((key, index), round, size / 2.0, palette.lift);
                        let sign = place.centered(14.0, 14.0);
                        canvas.glyph((key, "auto"), sign, Glyph::Wave, palette.text);
                    } else {
                        let sample = theme.palette(palette.dark, None, palette.accent);
                        canvas.fill((key, index), round, size / 2.0, sample.low);
                        let color = palette.text.alpha(0.22);
                        let edge = Content::Ring { radius: size / 2.0, width: 1.0, color };
                        canvas.add((key, index, "edge"), round, edge);
                        let dot = place.centered(8.0, 8.0);
                        canvas.fill((key, index, "dot"), dot, 4.0, sample.accent);
                    }
                    if theme == settings.theme {
                        let ring = Content::Ring { radius: 13.0, width: 1.5, color: palette.text };
                        canvas.add((key, "ring"), place.centered(26.0, 26.0), ring);
                    }
                    canvas.hit(place, hit);
                }
                let below = DipRect { y: place.y + 20.0, height: 16.0, ..place };
                let name = shown.name();
                canvas.text((key, name), below, name, 11.5, true, Align::Right, palette.muted);
            }
            Kind::Accent => {
                let now = settings.accent.0;
                let step = 30.0;
                let left = right - step * COLORS.len() as f32 + 6.0;
                for (index, color) in COLORS.into_iter().enumerate() {
                    let hit = Hit::Color(key, color);
                    let place = DipRect::new(left + index as f32 * step, place.y + 4.0, 24.0, 24.0);
                    if color == now {
                        let ring = Content::Ring { radius: 15.0, width: 2.0, color: palette.text };
                        canvas.add((key, index, "ring"), place.centered(30.0, 30.0), ring);
                    }
                    let fill = color.map_or(palette.lift, Color::rgb);
                    let size = if canvas.is_over(&hit) { 24.0 } else { 21.0 };
                    canvas.fill((key, index), place.centered(size, size), size / 2.0, fill);
                    if color.is_none() {
                        let sign = place.centered(15.0, 15.0);
                        canvas.glyph((key, "auto"), sign, Glyph::Wave, palette.text);
                    }
                    canvas.hit(place, hit);
                }
            }
            Kind::Text { hint } => self.text_field(canvas, key, value, hint, place),
            Kind::List => self.text_field(canvas, key, value, "Names, with commas between", place),
        }
    }

    fn text_field(
        &self,
        canvas: &mut Canvas,
        key: &'static str,
        value: Option<toml::Value>,
        hint: &str,
        place: DipRect,
    ) {
        let palette = canvas.palette;
        let hit = Hit::Field(key);
        let typing = self.field.as_ref().filter(|(k, _)| *k == key).map(|(_, text)| text);
        let active = typing.is_some();
        let back = if canvas.is_over(&hit) { 1.0 } else { 0.8 };
        canvas.fill((key, "field"), place, 11.0, palette.lift.alpha(palette.lift.a * back));
        if active {
            let ring = Content::Ring { radius: 11.0, width: 1.5, color: palette.accent };
            canvas.add((key, "ring"), place, ring);
        }
        let inner = DipRect { x: place.x + 11.0, width: ROOM, ..place };
        // At rest it begins with its first letter.
        let resting = Field::new(text_of(value));
        let hint = if active { "" } else { hint };
        typing.unwrap_or(&resting).show(canvas, key, inner, SIZE, hint, active);
        canvas.hit(place, hit);
    }
}

/// Of the small drawing of a style.
const SAMPLE: (f32, f32) = (40.0, 28.0);

/// How much of a row the control needs. The words get the rest.
fn control_width(kind: Kind, measure: &dyn Measure) -> f32 {
    match kind {
        Kind::Choice(all) => {
            let words = all.iter().map(|(_, word)| chip_width(word, measure));
            words.sum::<f32>() + 6.0 * (all.len() - 1) as f32
        }
        Kind::Style => Style::ALL.len() as f32 * (SAMPLE.0 + 6.0) - 6.0,
        _ => CONTROL,
    }
}

fn chip_width(word: &str, measure: &dyn Measure) -> f32 {
    measure.width(word, 12.5, true) + 24.0
}

/// The bar in this style, far away.
fn sample(canvas: &mut Canvas, style: StyleName, place: DipRect) {
    let palette = canvas.palette;
    // Left edge and width of each island, then the height, the corners and the
    // room below.
    let (islands, height, radius, edge): (&[(f32, f32)], _, _, _) = match style {
        StyleName::Tide => (&[(4.0, 7.0), (13.0, 14.0), (29.0, 7.0)], 9.0, 3.0, 3.0),
        StyleName::Pebble => (&[(5.0, 7.0), (14.0, 12.0), (28.0, 7.0)], 7.0, 3.5, 4.0),
        StyleName::Deck => (&[(4.0, 6.0), (11.0, 18.0), (30.0, 6.0)], 6.0, 1.0, 2.0),
        StyleName::Harbor => (&[(5.0, 30.0)], 9.0, 3.0, 3.0),
        StyleName::Shore => (&[(0.0, 40.0)], 9.0, 6.9, 0.0),
        StyleName::Buoys => (&[(3.0, 7.0), (12.0, 7.0), (21.0, 7.0), (30.0, 7.0)], 7.0, 3.5, 4.0),
        StyleName::Drift => (&[(5.0, 5.0), (13.5, 5.0), (22.0, 5.0), (30.5, 5.0)], 5.0, 1.5, 6.0),
        StyleName::Skiff => (&[(9.0, 4.0), (14.5, 11.0), (27.0, 4.0)], 4.0, 1.5, 2.0),
    };
    // Icons without glass are bright, and so is the light of an app.
    let color = palette.text.alpha(if style == StyleName::Drift { 0.9 } else { 0.55 });
    let y = place.y + place.height - edge - height;
    for (index, (x, width)) in islands.iter().enumerate() {
        let island = DipRect::new(place.x + x, y, *width, height);
        canvas.fill(("sample", style, index), island, radius, color);
    }
    let light = match style {
        StyleName::Harbor | StyleName::Shore => DipRect::new(place.x + 17.0, y, 6.0, 2.5),
        StyleName::Tide | StyleName::Skiff => {
            DipRect::new(place.x + 18.0, y + height - 2.5, 5.0, 1.5)
        }
        StyleName::Deck => DipRect::new(place.x + 14.0, y, 9.0, height),
        _ => return,
    };
    canvas.fill(("light", style), light, 1.0, palette.accent);
}

fn item(key: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.key == key)
}

/// A text, or the names of a list with commas between them.
fn text_of(value: Option<toml::Value>) -> String {
    match value {
        Some(toml::Value::String(text)) => text,
        Some(toml::Value::Array(names)) => {
            names.iter().filter_map(|n| n.as_str()).collect::<Vec<_>>().join(", ")
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Touch;
    use crate::color::Palette;
    use crate::frame::Estimate;

    /// Every control of every page, as one long list.
    fn hits(settings: &Settings) -> Vec<Hit> {
        let palette = Palette::sample(true);
        let rect = DipRect::new(30.0, 40.0, PANEL.0, PANEL.1);
        let mut all = Vec::new();
        for group in Group::ALL {
            let mut options = Options { group: Some(group), ..Default::default() };
            loop {
                let mut canvas =
                    Canvas::new("panel", rect, None, &palette, &Estimate, Touch::default());
                options.panel(&mut canvas, settings);
                for node in &canvas.nodes {
                    let r = node.rect;
                    let good = r.x >= rect.x
                        && r.x + r.width <= rect.x + rect.width + 0.1
                        && r.y + r.height <= rect.y + rect.height + 0.1;
                    assert!(good, "{group:?}: {node:?}");
                }
                all.extend(canvas.all_hits().cloned());
                if !options.scroll(-1) {
                    break;
                }
            }
        }
        all
    }

    #[test]
    fn every_setting_can_be_changed_in_the_window() {
        let settings = Settings::default();
        let hits = hits(&settings);
        for item in ITEMS {
            let mut changed = false;
            for hit in &hits {
                let mut options = Options::default();
                let mut wish = options.act(hit, &settings);
                if *hit == Hit::Field(item.key) {
                    options.typed("Something");
                    wish = options.key(Key::Enter);
                }
                if let Wish::Change(key, value) = wish
                    && key == item.key
                {
                    let mut new = settings.clone();
                    assert!(new.set(key, value.clone()), "{key} can't be {value}");
                    changed |= new != settings;
                }
            }
            assert!(changed, "{} can't be changed", item.key);
        }
    }

    #[test]
    fn a_number_stays_in_its_limits() {
        let mut options = Options::default();
        let settings = Settings { size: 160, ..Default::default() };
        let more = options.act(&Hit::StepBy("size", 1), &settings);
        assert_eq!(more, Wish::Change("size", 160.into()));
        let less = options.act(&Hit::StepBy("size", -1), &settings);
        assert_eq!(less, Wish::Change("size", 155.into()));
    }

    #[test]
    fn text_is_kept_on_enter_or_a_click_elsewhere_and_lost_on_escape() {
        let settings = Settings { games: vec!["a.exe".into()], ..Default::default() };
        let mut options = Options::default();
        options.act(&Hit::Field("games"), &settings);
        options.typed(", b.exe ,");
        let names: toml::Value = vec!["a.exe", "b.exe"].into();
        assert_eq!(options.leave_field(&Hit::Field("games")), Wish::Stay);
        let kept = options.leave_field(&Hit::Group(Group::Look));
        assert_eq!(kept, Wish::Change("games", names));
        options.act(&Hit::Field("games"), &settings);
        options.typed("x");
        assert_eq!(options.key(Key::Escape), Wish::Stay);
        assert_eq!(options.key(Key::Enter), Wish::Stay, "nothing is being typed any more");
        assert_eq!(options.key(Key::Escape), Wish::Close);
    }
}
