//! The bar on one monitor: where everything is, what is under the pointer, and
//! what it looks like.

use crate::apps::App;
use crate::color::Palette;
use crate::date::Date;
use crate::frame::{Align, Content, Glass, Measure, Node, NodeId};
use crate::glyph::Glyph;
use crate::layout::DipRect;
use crate::pill::{Face, Volume};
use crate::quick::{Battery, Connection};
use crate::style::{Form, Mark, Place, Sign, Style, StyleName};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClockText {
    pub time: String,
    pub date: String,
    pub today: Date,
    /// 0 is Monday.
    pub first_weekday: u8,
}

/// Something that reacts to the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Start,
    App(u64),
    Pill,
    /// Network and battery, next to the clock.
    Status,
    Clock,
    /// The name of the app in front, on the strip at the top.
    Window,
    /// The left edge of the screen, where the strip with windows comes out.
    Edge,
    /// The lower right corner of the screen, for the quick note.
    Corner,
    /// A round button over the ones of the window in front.
    Title(crate::titles::Button),
    /// A part of an island with nothing on it.
    Empty,
}

/// Everything the bar shows.
#[derive(Clone, Copy)]
pub struct BarContent<'a> {
    pub apps: &'a [App],
    /// The window in front.
    pub active: isize,
    pub clock: &'a ClockText,
    pub start: bool,
    pub pill: Option<&'a Face>,
    /// Takes the place of the pill's face for a moment.
    pub volume: Option<Volume>,
    pub status: Option<Status<'a>>,
    /// What appears above the icon under the pointer.
    pub label: Label,
    /// The strip at the top is on. The signs and the clock are up there then.
    pub top: bool,
    /// Name and title of the window in front.
    pub front: Option<(&'a str, &'a str)>,
    /// The pointer holds this app's icon, with its middle here.
    pub dragged: Option<(u64, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Label {
    Nothing,
    #[default]
    Name,
    /// The volume of this app alone. `None` if it has no sound.
    Volume(Option<Volume>),
    /// Files are being carried over it.
    OpenWith,
}

/// The small signs next to the clock.
#[derive(Debug, Clone, Copy)]
pub struct Status<'a> {
    pub connection: &'a Connection,
    pub battery: Option<Battery>,
    /// A dot for notifications that nobody has seen.
    pub news: bool,
}

impl Status<'_> {
    /// The size of a sign, and the width of all of them with their edges.
    fn sizes(&self, style: &Style) -> (f32, f32) {
        let sign = (style.text * 1.45).round();
        let battery = if self.battery.is_some() { sign * 1.55 } else { 0.0 };
        (sign, (style.height * 0.3 + sign + battery + sign * 0.2).ceil())
    }
}

/// The place for the bar, in dips from the monitor's upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f32,
    pub right: f32,
    /// The strip hangs below this line.
    pub top: f32,
    /// The bar floats above this line.
    pub bottom: f32,
    /// Clicks between an island and the edge of the screen count too. Only when
    /// that place belongs to the bar.
    pub owned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pointer {
    pub over: Option<Target>,
    pub pressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Island {
    Start,
    Apps,
    Pill,
    Clock,
    Window,
    Signs,
    /// Everything in one.
    Whole,
    /// An app with an island of its own.
    App(u64),
}

pub struct Bar {
    pub style: Style,
    area: Area,
    islands: Vec<(Island, DipRect)>,
    slots: Vec<(Target, DipRect)>,
    dividers: Vec<DipRect>,
    /// The width that everything takes.
    needs: f32,
    /// This is the strip at the top.
    hangs: bool,
    pub strip: Option<Box<Self>>,
}

/// Height that maximized windows leave free for the strip at the top.
pub const STRIP: f32 = 34.0;
const STRIP_EDGE: f32 = 4.0;

const LABEL_SIZE: f32 = 12.5;
/// Width of the line that shows an app's volume.
const METER: f32 = 84.0;

/// An icon slot, which is wider when it also has a name.
fn slot_width(app: &App, active: isize, style: &Style, measure: &dyn Measure) -> f32 {
    if style.mark != Mark::Name || !app.is_active(active) {
        return style.slot;
    }
    let text = measure.width(&app.name, style.text, true).min(style.slot * 4.0);
    (style.slot + text + style.slot * 0.35).ceil()
}

/// The left edge of each part. `total` is their width with the gaps.
fn spread(parts: &[(Island, f32)], style: &Style, area: Area, total: f32) -> Vec<f32> {
    let next_to = |parts: &[(Island, f32)], mut x: f32| -> Vec<f32> {
        let mut places = Vec::new();
        for (_, width) in parts {
            places.push(x);
            x += width + style.gap;
        }
        places
    };
    let edge = style.edge.max(8.0) + if style.form == Form::Joined { style.padding } else { 0.0 };
    let first = (area.left + edge).round();
    let last = (area.right - edge - total).round();
    let middle = ((area.left + area.right - total) / 2.0).round();
    if style.form != Form::Full {
        let x = match style.place {
            Place::Left => first,
            Place::Center => middle,
            Place::Right => last,
        };
        return next_to(parts, x);
    }
    // Start and the apps belong together. The pill and the clock use the edges.
    let inner = parts.iter().take_while(|(i, _)| matches!(i, Island::Start | Island::Apps));
    let count = inner.clone().count();
    let width = inner.map(|(_, w)| w + style.gap).sum::<f32>() - style.gap;
    let clock = parts.iter().find(|(i, _)| *i == Island::Clock).map_or(0.0, |(_, w)| *w);
    let pill = parts.iter().find(|(i, _)| *i == Island::Pill).map_or(0.0, |(_, w)| *w);
    let (left, right) = (area.left + style.padding, area.right - style.padding);
    let beside = |width: f32| if width > 0.0 { width + style.gap } else { 0.0 };
    let (x, pill_at) = match style.place {
        Place::Center => {
            let (first, last) = (left + beside(pill), right - beside(clock) - width);
            let middle = (area.left + area.right - width) / 2.0;
            // On a narrow screen the middle may be taken.
            (middle.min(last).max(first), left)
        }
        Place::Left => (left, right - beside(clock) - pill),
        Place::Right => (right - beside(clock) - width, left),
    };
    let mut places = next_to(&parts[..count], x.round());
    for (island, width) in &parts[count..] {
        places.push(if *island == Island::Pill { pill_at } else { right - width }.round());
    }
    places
}

fn clock_width(clock: &ClockText, style: &Style, measure: &dyn Measure) -> f32 {
    let time = measure.width(&clock.time, style.text + 1.5, true);
    let date = measure.width(&clock.date, style.text - 1.5, false);
    let text = if style.is_tall() { time.max(date) } else { time + 8.0 + date };
    (text + style.height * 0.6).ceil()
}

impl Bar {
    pub fn layout(content: &BarContent, style: Style, area: Area, measure: &dyn Measure) -> Self {
        let room = area.right - area.left - 2.0 * style.edge;
        let mut fitted = style;
        let mut bar = Self::place(content, fitted, area, measure);
        // Text doesn't shrink with everything else, so one step may not be enough.
        for _ in 0..4 {
            if bar.needs <= room {
                break;
            }
            fitted = fitted.scaled((room / bar.needs).clamp(0.3, 0.98));
            bar = Self::place(content, fitted, area, measure);
        }
        bar.strip = content.top.then(|| Box::new(Self::hang(content, area, measure)));
        bar
    }

    /// The strip at the top is a small bar of its own: the window in front on
    /// the left, the signs and the clock on the right.
    fn hang(content: &BarContent, area: Area, measure: &dyn Measure) -> Self {
        let style = Style {
            height: STRIP - STRIP_EDGE - 2.0,
            radius: 14.0,
            edge: STRIP_EDGE,
            text: 12.5,
            ..Style::get(StyleName::Pebble)
        };
        let island = |x, width| DipRect::new(x, area.top + style.edge, width, style.height);
        let most = (area.right - area.left) * 0.4;
        let (name, title) = front_text(content);
        let title = match title {
            "" => 0.0,
            title => 10.0 + measure.width(title, style.text - 0.5, false),
        };
        let width = 28.0 + measure.width(name, style.text + 0.5, true) + title;
        let window = island(area.left + 8.0, width.min(most).ceil());
        let signs = content.status.map_or(0.0, |s| s.sizes(&style).1);
        let news = content.status.is_some_and(|s| s.news);
        let clock = clock_width(content.clock, &style, measure) + if news { 9.0 } else { 0.0 };
        let right = island(area.right - 8.0 - signs - clock, signs + clock);
        let mut slots = vec![(Target::Window, window)];
        if signs > 0.0 {
            slots.push((Target::Status, DipRect { width: signs, ..right }));
        }
        slots.push((Target::Clock, DipRect { x: right.x + signs, width: clock, ..right }));
        let islands = vec![(Island::Window, window), (Island::Signs, right)];
        let (dividers, needs) = (Vec::new(), 0.0);
        Self { style, area, islands, slots, dividers, needs, hangs: true, strip: None }
    }

    fn place(content: &BarContent, style: Style, area: Area, measure: &dyn Measure) -> Self {
        let pinned = content.apps.iter().filter(|a| a.pin.is_some()).count();
        let divided = pinned > 0 && pinned < content.apps.len();
        let divider_room = if divided { style.slot * 0.3 } else { 0.0 };
        let widths: Vec<f32> =
            content.apps.iter().map(|a| slot_width(a, content.active, &style, measure)).collect();

        let mut parts = Vec::new();
        if content.start {
            parts.push((Island::Start, style.height));
        }
        if !content.apps.is_empty() {
            let inner = widths.iter().sum::<f32>() + divider_room;
            parts.push((Island::Apps, inner + 2.0 * style.padding));
        }
        if let Some(face) = content.pill {
            parts.push((Island::Pill, face.width(&style, measure)));
        }
        let signs = content.status.map_or(0.0, |s| s.sizes(&style).1);
        if !content.top {
            parts.push((Island::Clock, signs + clock_width(content.clock, &style, measure)));
        }

        let gaps = style.gap * (parts.len() as f32 - 1.0);
        let shared = matches!(style.form, Form::Joined | Form::Full);
        let ends = if shared { 2.0 * style.padding } else { 0.0 };
        let needs = parts.iter().map(|(_, w)| w).sum::<f32>() + gaps + ends;
        let y = area.bottom - style.edge - style.height;
        let places = spread(&parts, &style, area, needs - ends);
        let (islands, slots, dividers) = (Vec::new(), Vec::new(), Vec::new());
        let mut bar =
            Self { style, area, islands, slots, dividers, needs, hangs: false, strip: None };
        match (style.form, places.first(), places.last()) {
            (Form::Full, ..) => {
                let rect = DipRect::new(area.left, y, area.right - area.left, style.height);
                bar.islands.push((Island::Whole, rect));
            }
            (Form::Joined, Some(first), Some(last)) => {
                let left = first - style.padding;
                let right = last + parts.last().map_or(0.0, |(_, w)| *w) + style.padding;
                bar.islands
                    .push((Island::Whole, DipRect::new(left, y, right - left, style.height)));
            }
            _ => {}
        }
        for ((island, width), x) in parts.into_iter().zip(places) {
            let rect = DipRect::new(x, y, width, style.height);
            if !shared && !(style.form == Form::Bubbles && island == Island::Apps) {
                bar.islands.push((island, rect));
            }
            if style.form == Form::Joined && !bar.slots.is_empty() {
                bar.divide(x - style.gap / 2.0);
            }
            match island {
                Island::Start => bar.slots.push((Target::Start, rect)),
                Island::Pill => bar.slots.push((Target::Pill, rect)),
                Island::Clock => {
                    if signs > 0.0 {
                        bar.slots.push((Target::Status, DipRect { width: signs, ..rect }));
                    }
                    let clock = DipRect::new(rect.x + signs, y, width - signs, style.height);
                    bar.slots.push((Target::Clock, clock));
                }
                // Not among the parts.
                Island::Window | Island::Signs | Island::Whole | Island::App(_) => {}
                Island::Apps => {
                    let mut left = x + style.padding;
                    for (index, (app, width)) in content.apps.iter().zip(&widths).enumerate() {
                        if divided && index == pinned {
                            bar.divide(left + divider_room / 2.0);
                            left += divider_room;
                        }
                        let slot = DipRect::new(left, y, *width, style.height);
                        if style.form == Form::Bubbles {
                            let own = slot.centered(width - style.gap, style.height);
                            bar.islands.push((Island::App(app.id), own));
                        }
                        bar.slots.push((Target::App(app.id), slot));
                        left += width;
                    }
                }
            }
        }
        bar
    }

    /// A thin line with its middle at `x`.
    fn divide(&mut self, x: f32) {
        let height = self.style.height * 0.42;
        let y = self.area.bottom - self.style.edge - (self.style.height + height) / 2.0;
        self.dividers.push(DipRect::new(x - 0.75, y, 1.5, height));
    }

    /// The light under something that the pointer is over. On glass that others
    /// share, it stays away from the edges.
    fn light(&self, rect: DipRect) -> (DipRect, f32) {
        match self.style.form {
            Form::Joined | Form::Full => {
                let height = self.style.height - 10.0;
                (rect.centered(rect.width, height), self.style.inner_radius(height))
            }
            _ => (rect, self.style.radius),
        }
    }

    /// The upper edge.
    pub fn top(&self) -> f32 {
        self.area.bottom - self.style.edge - self.style.height
    }

    /// The parts of the screen that take clicks.
    pub fn input(&self) -> impl Iterator<Item = DipRect> + '_ {
        self.islands.iter().map(|(_, r)| self.reach(*r))
    }

    fn reach(&self, r: DipRect) -> DipRect {
        match (self.area.owned, self.hangs) {
            (false, _) => r,
            (true, false) => DipRect { height: self.area.bottom - r.y, ..r },
            (true, true) => {
                let top = self.area.top;
                DipRect { y: top, height: r.y + r.height - top, ..r }
            }
        }
    }

    /// Uses the resting places, not the grown icons. Otherwise an icon could
    /// grow away from under the pointer and flicker.
    pub fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        let slot = self.slots.iter().find(|(_, r)| self.reach(*r).contains(x, y));
        slot.map(|(t, _)| *t)
            .or_else(|| self.input().any(|r| r.contains(x, y)).then_some(Target::Empty))
            .or_else(|| self.strip.as_ref()?.target_at(x, y))
    }

    /// Here or on the strip at the top.
    pub fn rect_of(&self, target: Target) -> Option<DipRect> {
        self.own(target).or_else(|| self.strip.as_ref()?.own(target))
    }

    fn own(&self, target: Target) -> Option<DipRect> {
        self.slots.iter().find(|(t, _)| *t == target).map(|(_, r)| *r)
    }

    /// Panels and menus of this place open downwards.
    pub fn is_at_top(&self, target: Target) -> bool {
        self.strip.as_ref().is_some_and(|strip| strip.own(target).is_some())
    }

    pub fn icon_id(app: u64) -> NodeId {
        NodeId::of(("icon", app))
    }

    /// Everything that jumps when the app starts.
    pub fn icon_ids(app: &App) -> Vec<NodeId> {
        let small = app.inside.iter().flat_map(|inside| 0..inside.images.len());
        let small = small.map(|index| NodeId::of(("small icon", app.id, index)));
        [Self::icon_id(app.id)].into_iter().chain(small).collect()
    }

    /// Relative size of an app's icon: 1 at rest.
    fn scale_of(&self, app: u64, pointer: Pointer) -> f32 {
        let position = |t: Target| self.slots.iter().position(|(slot, _)| *slot == t);
        let Some(over @ Target::App(_)) = pointer.over else { return 1.0 };
        let (Some(here), Some(hovered)) = (position(Target::App(app)), position(over)) else {
            return 1.0;
        };
        match here.abs_diff(hovered) {
            0 if pointer.pressed => 0.9,
            0 => 1.0 + self.style.growth,
            1 => 1.0 + self.style.growth * 0.35,
            _ => 1.0,
        }
    }

    pub fn nodes(
        &self,
        content: &BarContent,
        palette: &Palette,
        pointer: Pointer,
        measure: &dyn Measure,
        out: &mut Vec<Node>,
    ) {
        let style = &self.style;
        // Moves something with the icon that the pointer holds.
        let held = |app: u64, rect: DipRect| match content.dragged {
            Some((id, x)) if id == app => DipRect { x: x - rect.width / 2.0, ..rect },
            _ => rect,
        };
        let is_held = |app: u64| content.dragged.is_some_and(|(id, _)| id == app);
        for (island, rect) in &self.islands {
            if style.form == Form::Free && *island == Island::Apps {
                continue;
            }
            // Its own glass moves with it, and is painted last.
            if matches!(island, Island::App(app) if is_held(*app)) {
                continue;
            }
            // From edge to edge there are no corners.
            let radius = if style.form == Form::Full { 0.0 } else { style.radius };
            let glass = glass(palette, style.tint, radius);
            out.push(Node::new(NodeId::of(("island", island)), *rect, Content::Glass(glass)));
        }
        for (index, rect) in self.dividers.iter().enumerate() {
            let color = palette.text.alpha(0.18);
            let line = Content::Fill { radius: 0.75, color };
            out.push(Node::new(NodeId::of(("divider", index)), *rect, line));
        }
        for app in content.apps.iter().filter(|a| !is_held(a.id)) {
            if let Some(slot) = self.own(Target::App(app.id)) {
                self.app_nodes(app, slot, content.active, palette, pointer, measure, out);
            }
        }
        if let Some(app) = content.apps.iter().find(|a| is_held(a.id))
            && let Some(slot) = self.own(Target::App(app.id))
        {
            let from = out.len();
            for (island, rect) in &self.islands {
                if *island == Island::App(app.id) {
                    let glass = Content::Glass(glass(palette, style.tint, style.radius));
                    let id = NodeId::of(("island", island));
                    out.push(Node::new(id, held(app.id, *rect), glass));
                }
            }
            let slot = held(app.id, slot);
            self.app_nodes(app, slot, content.active, palette, pointer, measure, out);
            // It keeps up with the pointer. The others slide aside.
            out[from..].iter_mut().for_each(|node| node.still = true);
        }
        if let Some(rect) = self.own(Target::Start) {
            start_nodes(rect, style.sign, palette, pointer, out);
        }
        if let (Some(rect), Some(face)) = (self.own(Target::Pill), content.pill) {
            if pointer.over == Some(Target::Pill) {
                let (place, radius) = self.light(rect);
                let light = Content::Fill { radius, color: palette.lift };
                out.push(Node::new(NodeId::of("pill light"), place, light));
            }
            match content.volume {
                Some(volume) => volume.nodes(rect, palette, out),
                None => face.nodes(rect, style, palette, out),
            }
        }
        if let (Some(rect), Some(status)) = (self.own(Target::Status), content.status) {
            self.status_nodes(rect, &status, palette, pointer, out);
        }
        if let Some(rect) = self.own(Target::Clock) {
            self.clock_nodes(rect, content.clock, palette, measure, out);
            if content.status.is_some_and(|s| s.news) {
                let size = (style.height * 0.12).max(5.0);
                let (x, y) = match self.hangs {
                    false => (rect.x + rect.width - size * 2.1, rect.y + size * 1.7),
                    true => (rect.x + rect.width - 13.0, rect.y + (rect.height - size) / 2.0),
                };
                let dot = Content::Fill { radius: size / 2.0, color: palette.accent };
                out.push(Node::new(NodeId::of("news"), DipRect::new(x, y, size, size), dot));
            }
        }
        if let Some(rect) = self.own(Target::Window) {
            window_nodes(rect, content, style, palette, pointer, measure, out);
        }
        if let Some(over @ Target::App(id)) = pointer.over
            && let Some(app) = content.apps.iter().find(|a| a.id == id)
            && let Some(slot) = self.own(over)
        {
            let (text, volume) = match content.label {
                Label::Nothing => return,
                Label::Name => (app.name.clone(), None),
                Label::OpenWith if app.can_open_files() => {
                    (format!("Open with {}", app.name), None)
                }
                Label::OpenWith => (app.name.clone(), None),
                Label::Volume(None) => (format!("{} has no sound", app.name), None),
                Label::Volume(volume) => (app.name.clone(), volume),
            };
            self.label_nodes(&text, volume, slot, palette, measure, out);
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the same ones as in `nodes`")]
    fn app_nodes(
        &self,
        app: &App,
        slot: DipRect,
        active: isize,
        palette: &Palette,
        pointer: Pointer,
        measure: &dyn Measure,
        out: &mut Vec<Node>,
    ) {
        let style = &self.style;
        let (open, active) = (app.is_open(), app.is_active(active));
        let icon_slot = DipRect { width: style.slot, ..slot };
        let middle = slot.y + slot.height / 2.0;
        let mark_id = NodeId::of(("mark", app.id));
        let mut icon = icon_slot.centered(style.icon, style.icon);
        match style.mark {
            Mark::Line => {
                let height = (style.height * 0.06).round().max(3.0);
                // Icon and line together sit in the middle.
                icon.y -= height * 0.9;
                if open {
                    let width = if active { style.icon * 0.46 } else { height };
                    let x = slot.x + (slot.width - width) / 2.0;
                    let y = icon.y + icon.height + height * 0.9;
                    let color = match (active, app.is_calling()) {
                        (true, _) | (_, true) => palette.accent,
                        _ => palette.text.alpha(0.55),
                    };
                    let place = DipRect::new(x, y, width, height);
                    if style.form == Form::Free {
                        // The wallpaper may have the same color.
                        let edge = height + 3.0;
                        let color = palette.base.alpha(0.75);
                        let back = Content::Fill { radius: edge / 2.0, color };
                        let id = NodeId::of(("mark edge", app.id));
                        out.push(Node::new(id, place.centered(width + 3.0, edge), back));
                    }
                    let content = Content::Fill { radius: height / 2.0, color };
                    out.push(Node::new(mark_id, place, content));
                }
            }
            Mark::Ring => {
                let size = match style.form {
                    Form::Bubbles => style.height,
                    _ => (style.slot * 0.86).min(style.height - 4.0),
                };
                let tile = icon_slot.centered(size, size);
                let radius = style.inner_radius(size);
                if open {
                    self.glass_below(app, tile, radius, palette, out);
                    let content = Content::Fill { radius, color: palette.lift };
                    out.push(Node::new(NodeId::of(("tile", app.id)), tile, content));
                }
                if active || app.is_calling() {
                    let color = palette.accent.alpha(if active { 1.0 } else { 0.55 });
                    let content = Content::Ring { radius, width: 2.0, color };
                    out.push(Node::new(mark_id, tile, content));
                }
            }
            Mark::Lamp => {
                let height = (style.height * 0.055).round().max(3.0);
                let (inset, own) = match style.form {
                    Form::Bubbles => (0.0, style.gap),
                    _ => (4.0, 3.0),
                };
                let tile = slot.centered(slot.width - own, slot.height - 2.0 * inset);
                let radius = style.inner_radius(tile.height);
                if open {
                    self.glass_below(app, tile, radius, palette, out);
                }
                if active || app.is_calling() {
                    // The light falls down from the lamp.
                    let color = palette.accent.alpha(if active { 0.2 } else { 0.4 });
                    let id = NodeId::of(("tile", app.id));
                    out.push(Node::new(id, tile, Content::Fill { radius, color }));
                }
                if open {
                    let width = if active { style.icon * 0.62 } else { height };
                    let x = slot.x + (slot.width - width) / 2.0;
                    let y = slot.y + inset.max(2.0);
                    let color = if active { palette.accent } else { palette.text.alpha(0.55) };
                    let lamp = Content::Fill { radius: height / 2.0, color };
                    out.push(Node::new(mark_id, DipRect::new(x, y, width, height), lamp));
                }
                icon.y += height * 0.5;
            }
            Mark::Name => {
                let (height, side) = match style.form {
                    Form::Bubbles => (style.height, style.gap / 2.0),
                    _ => ((style.slot * 0.88).min(style.height - 4.0), 1.5),
                };
                let width = slot.width - 2.0 * side;
                let tile = DipRect::new(slot.x + side, middle - height / 2.0, width, height);
                if open {
                    let color = match (active, app.is_calling()) {
                        (true, _) => palette.accent.alpha(0.26),
                        (_, true) => palette.accent.alpha(0.5),
                        _ => palette.lift,
                    };
                    let radius = style.inner_radius(height);
                    self.glass_below(app, tile, radius, palette, out);
                    out.push(Node::new(mark_id, tile, Content::Fill { radius, color }));
                }
                if active {
                    let left = slot.x + style.slot;
                    let rect = DipRect::new(
                        left,
                        slot.y,
                        slot.x + slot.width - left - style.slot * 0.3,
                        slot.height,
                    );
                    let id = NodeId::of(("name", app.id));
                    out.push(self.text(id, rect, &app.name, 0.0, true, Align::Left, palette.text));
                }
            }
        }
        let scale = self.scale_of(app.id, pointer);
        let grown = icon.centered(icon.width * scale, icon.height * scale);
        match app.image {
            _ if app.is_folder() => self.folder_nodes(app, grown, palette, out),
            Some(image) => {
                let node = Node::new(Self::icon_id(app.id), icon, Content::Image(image));
                out.push(Node { scale, ..node });
            }
            // Until the icon is loaded: the first letter on a tile.
            None => {
                let tile = Content::Fill { radius: icon.width * 0.24, color: palette.lift };
                out.push(Node { scale, ..Node::new(NodeId::of(("blank", app.id)), icon, tile) });
                let letter = app.name.chars().next().unwrap_or(' ').to_uppercase().to_string();
                let id = NodeId::of(("letter", app.id));
                let size = icon.width * 0.5 - style.text;
                let text = self.text(id, icon, &letter, size, true, Align::Center, palette.text);
                out.push(Node { scale, ..text });
            }
        }
        for (part, rect, content) in badge(app.unread, grown, palette, measure) {
            out.push(Node::new(NodeId::of(("badge", app.id, part)), rect, content));
        }
    }

    /// A tile with the first icons of the folder on it.
    fn folder_nodes(&self, app: &App, tile: DipRect, palette: &Palette, out: &mut Vec<Node>) {
        let radius = tile.width * 0.26;
        if self.style.form == Form::Free {
            let glass = Content::Glass(glass(palette, self.style.tint, radius));
            out.push(Node::new(NodeId::of(("folder glass", app.id)), tile, glass));
        }
        let back = Content::Fill { radius, color: palette.text.alpha(0.13) };
        out.push(Node::new(Self::icon_id(app.id), tile, back));
        let images = app.inside.as_ref().map_or(&[][..], |inside| &inside.images);
        let (size, step) = (tile.width * 0.36, tile.width * 0.42);
        // Up to two of them are in the middle.
        let edge = |count: usize| (tile.width - size - (count as f32 - 1.0) * step) / 2.0;
        let (left, top) = (edge(images.len().min(2)), edge(images.len().div_ceil(2)));
        for (index, image) in images.iter().enumerate() {
            let (column, row) = ((index % 2) as f32, (index / 2) as f32);
            let (x, y) = (tile.x + left + column * step, tile.y + top + row * step);
            let content = match image {
                Some(image) => Content::Image(*image),
                None => Content::Fill { radius: size * 0.24, color: palette.text.alpha(0.2) },
            };
            let id = NodeId::of(("small icon", app.id, index));
            out.push(Node::new(id, DipRect::new(x, y, size, size), content));
        }
    }

    /// On the wallpaper, a mark brings glass of its own. Otherwise its color or
    /// its name could be impossible to see.
    fn glass_below(
        &self,
        app: &App,
        tile: DipRect,
        radius: f32,
        palette: &Palette,
        out: &mut Vec<Node>,
    ) {
        if self.style.form == Form::Free {
            let glass = Content::Glass(glass(palette, self.style.tint, radius));
            out.push(Node::new(NodeId::of(("own glass", app.id)), tile, glass));
        }
    }

    fn status_nodes(
        &self,
        rect: DipRect,
        status: &Status,
        palette: &Palette,
        pointer: Pointer,
        out: &mut Vec<Node>,
    ) {
        let style = &self.style;
        let (size, _) = status.sizes(style);
        if pointer.over == Some(Target::Status) {
            let height = style.height * 0.66;
            let left = rect.x + style.height * 0.3 - size * 0.45;
            let y = rect.y + (style.height - height) / 2.0;
            let place = DipRect::new(left, y, rect.x + rect.width - left + size * 0.2, height);
            let light = Content::Fill { radius: height / 2.0, color: palette.lift };
            out.push(Node::new(NodeId::of("status light"), place, light));
        }
        let y = rect.y + (rect.height - size) / 2.0;
        let sign = DipRect::new(rect.x + style.height * 0.3, y, size, size);
        let glyph = Content::Glyph { glyph: status.connection.glyph(), color: palette.text };
        out.push(Node::new(NodeId::of("connection"), sign, glyph));
        if let Some(battery) = status.battery {
            let place = DipRect::new(sign.x + size * 1.25, sign.y, size * 1.3, size);
            battery.nodes("bar", place.centered(size * 1.3, size * 0.62), palette, out);
        }
    }

    fn clock_nodes(
        &self,
        rect: DipRect,
        clock: &ClockText,
        palette: &Palette,
        measure: &dyn Measure,
        out: &mut Vec<Node>,
    ) {
        let (time, date) = (NodeId::of("time"), NodeId::of("date"));
        if self.style.is_tall() {
            let line = self.style.text * 1.35;
            let top = rect.y + rect.height / 2.0 - line;
            let upper = DipRect::new(rect.x, top - 1.0, rect.width, line + 2.0);
            let lower = DipRect::new(rect.x, top + line, rect.width, line);
            out.push(self.text(time, upper, &clock.time, 1.5, true, Align::Center, palette.text));
            out.push(self.text(
                date,
                lower,
                &clock.date,
                -1.5,
                false,
                Align::Center,
                palette.muted,
            ));
        } else {
            let wide = measure.width(&clock.time, self.style.text + 1.5, true).ceil();
            let left = rect.x + rect.height * 0.3;
            let first = DipRect::new(left, rect.y, wide + 1.0, rect.height);
            let second = DipRect::new(
                left + wide + 8.0,
                rect.y,
                rect.width - wide - 8.0 - rect.height * 0.3,
                rect.height,
            );
            out.push(self.text(time, first, &clock.time, 1.5, true, Align::Left, palette.text));
            out.push(self.text(date, second, &clock.date, -1.5, false, Align::Left, palette.muted));
        }
    }

    /// A line of text above an icon, and a volume next to it.
    fn label_nodes(
        &self,
        name: &str,
        volume: Option<Volume>,
        slot: DipRect,
        palette: &Palette,
        measure: &dyn Measure,
        out: &mut Vec<Node>,
    ) {
        let height = 28.0;
        let meter = if volume.is_some() { METER + 52.0 } else { 0.0 };
        let text = (measure.width(name, LABEL_SIZE, false) + 24.0).min(320.0 - meter).ceil();
        let width = text + meter;
        let x = (slot.x + (self.style.slot - width) / 2.0)
            .clamp(self.area.left + 4.0, (self.area.right - width - 4.0).max(self.area.left + 4.0));
        let rect = DipRect::new(x.round(), slot.y - height - 12.0, width, height);
        out.push(Node::new(NodeId::of("label"), rect, Content::Glass(glass(palette, 0.86, 10.0))));
        let size = LABEL_SIZE - self.style.text;
        let id = NodeId::of("label text");
        let place = DipRect { width: text, ..rect };
        out.push(self.text(id, place, name, size, false, Align::Center, palette.text));
        let Some(volume) = volume else { return };
        let level = if volume.muted { 0.0 } else { volume.level.clamp(0.0, 1.0) };
        let line = DipRect { x: rect.x + text, width: METER, ..rect }.centered(METER, 5.0);
        let back = Content::Fill { radius: 2.5, color: palette.text.alpha(0.18) };
        out.push(Node::new(NodeId::of("label line"), line, back));
        let done = DipRect { width: (METER * level).max(5.0), ..line };
        let fill = Content::Fill { radius: 2.5, color: palette.accent };
        out.push(Node::new(NodeId::of("label level"), done, fill));
        let place = DipRect { x: rect.x + text + METER, width: 52.0 - 12.0, ..rect };
        let (id, percent) = (NodeId::of("label percent"), format!("{:.0}%", level * 100.0));
        out.push(self.text(id, place, &percent, size, true, Align::Right, palette.text));
    }

    /// `larger` is added to the style's text size.
    #[expect(clippy::too_many_arguments, reason = "each one is a plain property of the text")]
    fn text(
        &self,
        id: NodeId,
        rect: DipRect,
        text: &str,
        larger: f32,
        bold: bool,
        align: Align,
        color: crate::color::Color,
    ) -> Node {
        let size = self.style.text + larger;
        Node::new(id, rect, Content::Text { text: text.into(), size, bold, align, color })
    }
}

/// The number of messages, on the upper right corner of an icon.
pub fn badge(
    count: u32,
    icon: DipRect,
    palette: &Palette,
    measure: &dyn Measure,
) -> Vec<(&'static str, DipRect, Content)> {
    if count == 0 {
        return vec![];
    }
    let text = if count > 99 { "99+".into() } else { count.to_string() };
    let height = (icon.width * 0.44).max(13.0).round();
    let size = height * 0.66;
    let width = (measure.width(&text, size, true) + height * 0.5).ceil().max(height);
    let right = icon.x + icon.width + height * 0.3;
    let rect = DipRect::new(right - width, icon.y - height * 0.26, width, height);
    // Keeps it apart from an icon of the same color.
    let edge = rect.centered(width + 3.0, height + 3.0);
    let round = |rect: DipRect, color| Content::Fill { radius: rect.height / 2.0, color };
    let (bold, align, color) = (true, Align::Center, palette.on_accent);
    vec![
        ("edge", edge, round(edge, palette.base.alpha(0.9))),
        ("back", rect, round(rect, palette.accent)),
        ("number", rect, Content::Text { text, size, bold, align, color }),
    ]
}

pub fn glass(palette: &Palette, tint: f32, radius: f32) -> Glass {
    let tint = palette.tint(tint);
    let (low, tint) = (palette.low.alpha(tint), palette.base.alpha(tint));
    Glass { radius, tint, low, edge: palette.edge, shadow: palette.shadow }
}

/// What the strip says about the window in front.
fn front_text<'a>(content: &BarContent<'a>) -> (&'a str, &'a str) {
    let (name, title) = content.front.unwrap_or(("Desktop", ""));
    // Many programs only repeat their name.
    (name, if title == name { "" } else { title })
}

fn window_nodes(
    rect: DipRect,
    content: &BarContent,
    style: &Style,
    palette: &Palette,
    pointer: Pointer,
    measure: &dyn Measure,
    out: &mut Vec<Node>,
) {
    if pointer.over == Some(Target::Window) {
        let light = Content::Fill { radius: style.radius, color: palette.lift };
        out.push(Node::new(NodeId::of("window light"), rect, light));
    }
    let (name, title) = front_text(content);
    let room = rect.width - 28.0;
    let size = style.text + 0.5;
    let width = measure.width(name, size, true).ceil().min(room);
    let place = DipRect { x: rect.x + 14.0, width: width + 1.0, ..rect };
    let (bold, align) = (true, Align::Left);
    let text = Content::Text { text: name.into(), size, bold, align, color: palette.text };
    out.push(Node::new(NodeId::of("window name"), place, text));
    let left = width + 10.0;
    if !title.is_empty() && room > left + 20.0 {
        let place = DipRect { x: rect.x + 14.0 + left, width: room - left, ..rect };
        let (size, bold) = (style.text - 0.5, false);
        let text = Content::Text { text: title.into(), size, bold, align, color: palette.muted };
        out.push(Node::new(NodeId::of("window title"), place, text));
    }
}

/// The app's own sign: a moon on its orbit, because the moon makes the tide.
/// The others are for people who like something else.
fn start_nodes(
    rect: DipRect,
    sign: Sign,
    palette: &Palette,
    pointer: Pointer,
    out: &mut Vec<Node>,
) {
    let scale = match pointer.over {
        Some(Target::Start) if pointer.pressed => 0.9,
        Some(Target::Start) => 1.12,
        _ => 1.0,
    };
    let glyph = match sign {
        Sign::Moon => None,
        Sign::Wave => Some(Glyph::Wave),
        Sign::Drop => Some(Glyph::Drop),
        Sign::Tiles => {
            let size = (rect.height * 0.165).round();
            let far = size * 0.62;
            for (index, (x, y)) in
                [(-far, -far), (far, -far), (-far, far), (far, far)].iter().enumerate()
            {
                let place = rect.centered(size, size);
                let place = DipRect { x: place.x + x, y: place.y + y, ..place };
                // One of them is a moon.
                let (color, corner) =
                    if index == 1 { (palette.accent, 0.5) } else { (palette.text, 0.28) };
                let tile = Content::Fill { radius: size * corner, color };
                let id = NodeId::of(("start sign", index));
                out.push(Node { scale, ..Node::new(id, place, tile) });
            }
            return;
        }
    };
    if let Some(glyph) = glyph {
        let size = (rect.height * 0.54).round();
        let sign = Content::Glyph { glyph, color: palette.text };
        let id = NodeId::of("start sign");
        out.push(Node { scale, ..Node::new(id, rect.centered(size, size), sign) });
        return;
    }
    let size = (rect.height * 0.36).round();
    let orbit = rect.centered(size, size);
    let width = (rect.height * 0.045).max(2.0);
    let ring = Content::Ring { radius: size / 2.0, width, color: palette.text };
    out.push(Node { scale, ..Node::new(NodeId::of("orbit"), orbit, ring) });
    // On the ring at one o'clock.
    let moon = rect.height * 0.16;
    let reach = (size - width) / 2.0;
    let (x, y) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let place =
        DipRect::new(x + reach * 0.707 - moon / 2.0, y - reach * 0.707 - moon / 2.0, moon, moon);
    let fill = Content::Fill { radius: moon / 2.0, color: palette.accent };
    out.push(Node { scale, ..Node::new(NodeId::of("moon"), place, fill) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{Apps, Pin, WindowInfo};
    use crate::frame::Estimate;

    const AREA: Area = Area { left: 0.0, right: 1536.0, top: 0.0, bottom: 960.0, owned: false };

    fn apps(pins: usize, open: usize) -> Apps {
        let exe = |n: usize| format!(r"c:\app{n}.exe");
        let pins: Vec<_> = (0..pins)
            .map(|n| Pin {
                name: format!("App {n}"),
                open: exe(n),
                exe: Some(exe(n)),
                ..Pin::default()
            })
            .collect();
        let windows = (0..open)
            .map(|n| WindowInfo {
                handle: n as isize + 1,
                title: "t".into(),
                app_id: None,
                relaunch: None,
                // The first pin is open, the others aren't.
                exe: if n == 0 { exe(0) } else { exe(n + 100) },
                minimized: false,
                full: None,
                calling: false,
            })
            .collect();
        let mut apps = Apps::default();
        apps.update(&pins, windows);
        apps
    }

    fn content<'a>(apps: &'a Apps, clock: &'a ClockText) -> BarContent<'a> {
        BarContent {
            apps: &apps.list,
            active: 1,
            clock,
            start: true,
            pill: Some(&Face::Done),
            volume: None,
            status: None,
            label: Label::Name,
            top: false,
            front: None,
            dragged: None,
        }
    }

    fn clock() -> ClockText {
        ClockText { time: "17:03".into(), date: "Sat 26 Dec".into(), ..Default::default() }
    }

    /// The middle of all slots of one kind, and whether they lie apart.
    fn places(bar: &Bar) -> Vec<DipRect> {
        bar.slots.iter().map(|(_, r)| *r).collect()
    }

    #[test]
    fn every_form_has_its_islands() {
        for name in Style::ALL {
            let (apps, clock) = (apps(4, 3), clock());
            let style = Style::get(name);
            let bar = Bar::layout(&content(&apps, &clock), style, AREA, &Estimate);
            let mut rects: Vec<_> = bar.input().collect();
            rects.sort_by(|a, b| a.x.total_cmp(&b.x));
            let count = match style.form {
                Form::Islands | Form::Free => 4,
                Form::Joined | Form::Full => 1,
                Form::Bubbles => 3 + apps.list.len(),
            };
            assert_eq!(rects.len(), count, "{name:?}");
            let (first, last) = (rects[0], rects[count - 1]);
            // In the middle, or from edge to edge.
            assert!((first.x - (1536.0 - last.x - last.width)).abs() <= 1.0, "{name:?}");
            assert_eq!(style.form == Form::Full, first.width == 1536.0);
            for pair in rects.windows(2) {
                assert!(pair[1].x - pair[0].x - pair[0].width > 3.0, "{name:?}: {pair:?}");
            }
            assert!((first.y + first.height + style.edge - 960.0).abs() < 0.01);
            // Nothing that takes clicks lies on something else.
            let mut slots = places(&bar);
            slots.sort_by(|a, b| a.x.total_cmp(&b.x));
            for pair in slots.windows(2) {
                assert!(pair[1].x >= pair[0].x + pair[0].width - 0.01, "{name:?}: {pair:?}");
            }
        }
    }

    #[test]
    fn the_bar_can_be_at_a_side() {
        for name in Style::ALL {
            let (apps, clock) = (apps(4, 3), clock());
            let at = |place| {
                let style = Style { place, ..Style::get(name) };
                let bar = Bar::layout(&content(&apps, &clock), style, AREA, &Estimate);
                let app = bar.rect_of(Target::App(apps.list[0].id)).unwrap().x;
                let all = places(&bar);
                assert!(all.iter().all(|r| r.x >= 0.0 && r.x + r.width <= 1536.0), "{name:?}");
                app
            };
            let (left, middle, right) = (at(Place::Left), at(Place::Center), at(Place::Right));
            assert!(left < middle && middle < right, "{name:?}: {left} {middle} {right}");
            assert!(left < 160.0);
        }
    }

    #[test]
    fn everything_stays_on_a_narrow_screen() {
        let area = Area { left: 0.0, right: 700.0, top: 0.0, bottom: 480.0, owned: false };
        for name in Style::ALL {
            let (apps, clock) = (apps(20, 12), clock());
            let bar = Bar::layout(&content(&apps, &clock), Style::get(name), area, &Estimate);
            assert!(bar.needs <= 700.0, "{name:?}: {}", bar.needs);
            assert!(bar.input().all(|r| r.x >= 0.0));
        }
    }

    #[test]
    fn the_pointer_finds_what_is_drawn() {
        let (apps, clock) = (apps(2, 2), clock());
        let bar =
            Bar::layout(&content(&apps, &clock), Style::get(Default::default()), AREA, &Estimate);
        for app in &apps.list {
            let r = bar.rect_of(Target::App(app.id)).unwrap();
            let middle = (r.x + r.width / 2.0, r.y + r.height / 2.0);
            assert_eq!(bar.target_at(middle.0, middle.1), Some(Target::App(app.id)));
        }
        let island = bar.input().nth(1).unwrap();
        assert_eq!(bar.target_at(island.x + 1.0, island.y + 1.0), Some(Target::Empty));
        // The gap between two islands belongs to the window below.
        assert_eq!(bar.target_at(island.x - 2.0, island.y + 5.0), None);
        assert_eq!(bar.target_at(island.x + 20.0, 955.0), None);
    }

    #[test]
    fn an_owned_strip_takes_clicks_down_to_the_edge() {
        let (apps, clock) = (apps(2, 2), clock());
        let area = Area { owned: true, ..AREA };
        let bar =
            Bar::layout(&content(&apps, &clock), Style::get(Default::default()), area, &Estimate);
        let r = bar.rect_of(Target::App(apps.list[0].id)).unwrap();
        assert_eq!(bar.target_at(r.x + 5.0, 959.0), Some(Target::App(apps.list[0].id)));
    }

    #[test]
    fn the_strip_takes_the_clock_to_the_top() {
        let (apps, clock) = (apps(2, 2), clock());
        let title = "A document that somebody wrote ".repeat(20);
        for front in [None, Some(("Editor", "")), Some(("Editor", title.as_str()))] {
            let content = BarContent { top: true, front, ..content(&apps, &clock) };
            let area = Area { top: 20.0, owned: true, ..AREA };
            let bar = Bar::layout(&content, Style::get(Default::default()), area, &Estimate);
            assert_eq!(bar.input().count(), 3);
            let strip = bar.strip.as_ref().unwrap();
            let rects: Vec<_> = strip.input().collect();
            assert!(rects[0].x + rects[0].width < rects[1].x);
            assert!(rects.iter().all(|r| r.y == 20.0 && r.y + r.height < 20.0 + STRIP));
            assert!(bar.is_at_top(Target::Clock) && !bar.is_at_top(Target::Pill));
            // Up to the edge of the screen.
            let r = bar.rect_of(Target::Window).unwrap();
            assert_eq!(bar.target_at(r.x + 5.0, 20.0), Some(Target::Window));
            let mut nodes = Vec::new();
            let palette = Palette::sample(true);
            strip.nodes(&content, &palette, Pointer::default(), &Estimate, &mut nodes);
            let inside = |n: &Node| n.rect.x >= 0.0 && n.rect.x + n.rect.width <= 1536.0;
            assert!(nodes.iter().all(inside));
        }
    }

    #[test]
    fn only_the_hovered_icon_and_its_neighbors_grow() {
        let (apps, clock) = (apps(5, 0), clock());
        let content = content(&apps, &clock);
        let bar = Bar::layout(&content, Style::get(Default::default()), AREA, &Estimate);
        let over = Some(Target::App(apps.list[1].id));
        let scales = |pressed| -> Vec<f32> {
            let pointer = Pointer { over, pressed };
            apps.list.iter().map(|a| bar.scale_of(a.id, pointer)).collect()
        };
        let s = scales(false);
        assert!(s[1] > s[0] && s[0] == s[2] && s[0] > 1.0 && s[3] == 1.0, "{s:?}");
        assert!(scales(true)[1] < 1.0);
    }

    #[test]
    fn ids_are_unique_and_everything_is_inside_the_area() {
        for name in Style::ALL {
            let (apps, clock) = (apps(4, 4), clock());
            let content = content(&apps, &clock);
            let bar = Bar::layout(&content, Style::get(name), AREA, &Estimate);
            for over in [None, Some(Target::App(apps.list[0].id)), Some(Target::Start)] {
                let mut nodes = Vec::new();
                let palette = Palette::sample(true);
                bar.nodes(
                    &content,
                    &palette,
                    Pointer { over, pressed: false },
                    &Estimate,
                    &mut nodes,
                );
                let mut ids: Vec<_> = nodes.iter().map(|n| n.id).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), nodes.len());
                for node in &nodes {
                    let r = node.rect;
                    assert!(r.width > 0.0 && r.height > 0.0, "{node:?}");
                    assert!(r.x >= 0.0 && r.x + r.width <= 1536.0 && r.y + r.height <= 960.0);
                }
            }
        }
    }
}
