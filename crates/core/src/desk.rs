//! The widgets on the desktop. They lie behind all windows and take no clicks,
//! so the icons under them can still be used.

use crate::bar::{Area, ClockText, glass};
use crate::canvas::{Canvas, Touch};
use crate::cities::{self, City, Local, Sun, sun};
use crate::color::Palette;
use crate::date::{DAYS, MONTHS, WEEKDAYS};
use crate::frame::{Align, Content, Measure, Node};
use crate::layout::DipRect;
use crate::settings::{DeskSide, Settings};
use crate::weather::Weather;

/// A small card. A wide one is as wide as two of them and the gap.
const SMALL: f32 = 172.0;
const GAP: f32 = 12.0;
const WIDE: f32 = 2.0 * SMALL + GAP;
const RADIUS: f32 = 24.0;
/// Distance to the edges of the free area.
const MARGIN: f32 = 20.0;
const MOST_CITIES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    Clock,
    Month,
    World,
    Sun,
    Weather,
}

impl Card {
    const fn name(self) -> &'static str {
        match self {
            Self::Clock => "desk clock",
            Self::Month => "desk month",
            Self::World => "desk world",
            Self::Sun => "desk sun",
            Self::Weather => "desk weather",
        }
    }

    const fn size(self) -> (f32, f32) {
        match self {
            Self::Clock => (WIDE, 118.0),
            Self::Month | Self::World => (SMALL, 180.0),
            Self::Sun | Self::Weather => (SMALL, 132.0),
        }
    }
}

/// What the clocks of other cities say.
#[derive(Debug, Default)]
pub struct Desk {
    here: Option<Local>,
    /// In the order of the cities in the settings.
    there: Vec<Option<Local>>,
}

impl Desk {
    /// The time zones to ask for. The first one, without a name, is the PC's.
    pub fn wants(settings: &Settings) -> Option<Vec<String>> {
        let used = settings.widgets && (settings.widget_world || settings.widget_sun);
        let used = used || settings.day_night;
        used.then(|| {
            let mut zones = vec![String::new()];
            zones.extend(world(settings).map(|c| c.map_or("?", |c| c.zone).to_string()));
            if let Some(city) = cities::by_name(&settings.sun_place) {
                zones.push(city.zone.into());
            }
            zones
        })
    }

    pub fn set(&mut self, times: Vec<Option<Local>>) {
        let mut times = times.into_iter();
        self.here = times.next().flatten();
        self.there = times.collect();
    }

    pub fn nodes(
        &self,
        settings: &Settings,
        clock: &ClockText,
        weather: Option<&Result<Weather, String>>,
        area: Area,
        palette: &Palette,
        measure: &dyn Measure,
    ) -> Vec<Node> {
        let shown = [
            (Card::Clock, settings.widget_clock),
            (Card::Month, settings.widget_month),
            (Card::World, settings.widget_world),
            (Card::Sun, settings.widget_sun),
            (Card::Weather, settings.widget_weather && weather.is_some()),
        ];
        let left = match settings.widget_side {
            DeskSide::Left => area.left + MARGIN,
            DeskSide::Right => area.right - MARGIN - WIDE,
        };
        let mut nodes = Vec::new();
        let (mut x, mut y, mut row) = (0.0, area.top + MARGIN, 0.0);
        for card in shown.into_iter().filter(|(_, on)| *on).map(|(card, _)| card) {
            let (width, height) = card.size();
            if x + width > WIDE {
                (x, y, row) = (0.0, y + row + GAP, 0.0);
            }
            if y + height > area.bottom - MARGIN {
                break; // A small screen shows the first ones.
            }
            let rect = DipRect::new(left + x, y, width, height);
            let touch = Touch::default();
            let mut canvas = Canvas::new(card.name(), rect, None, palette, measure, touch);
            canvas.nodes[0].content = Content::Glass(glass(palette, 0.7, RADIUS));
            match card {
                Card::Clock => big_clock(&mut canvas, clock),
                Card::Month => month(&mut canvas, clock),
                Card::World => self.world(&mut canvas, settings),
                Card::Sun => self.sun(&mut canvas, settings),
                Card::Weather => weather.into_iter().for_each(|w| sky(&mut canvas, w)),
            }
            nodes.append(&mut canvas.nodes);
            x += width + GAP;
            row = row.max(height);
        }
        nodes
    }

    fn world(&self, canvas: &mut Canvas, settings: &Settings) {
        let palette = canvas.palette;
        let names = settings.cities.iter().take(MOST_CITIES);
        for (index, ((name, city), local)) in
            names.zip(world(settings)).zip(self.there.iter()).enumerate()
        {
            let y = 14.0 + index as f32 * 40.0;
            let upper = canvas.at(16.0, y, SMALL - 32.0, 19.0);
            let lower = canvas.at(16.0, y + 18.0, SMALL - 32.0, 15.0);
            let (time, note) = match (city, local, &self.here) {
                (Some(_), Some(there), Some(here)) => (there.time.as_str(), apart(there, here)),
                (Some(_), ..) => ("", String::new()),
                (None, ..) => ("", "Not in Cuttlebar's list".into()),
            };
            let room = canvas.measure.width(time, 13.5, true).ceil() + 2.0;
            let title = DipRect { width: upper.width - room - 4.0, ..upper };
            let name = city.map_or(name.as_str(), |c| c.name);
            canvas.text(("city", index), title, name, 12.5, true, Align::Left, palette.text);
            let place = DipRect { x: upper.x + upper.width - room, width: room, ..upper };
            if !time.is_empty() {
                let id = ("time", index);
                canvas.text(id, place, time, 13.5, true, Align::Right, palette.accent);
            }
            if !note.is_empty() {
                canvas.text(("note", index), lower, &note, 11.0, false, Align::Left, palette.muted);
            }
        }
    }

    /// The city from the settings, or the first one in the PC's time zone.
    fn sun_city(&self, settings: &Settings) -> Option<(&'static City, &Local)> {
        if settings.sun_place.trim().is_empty() {
            let here = self.here.as_ref()?;
            return Some((cities::by_zone(&here.zone)?, here));
        }
        let city = cities::by_name(&settings.sun_place)?;
        Some((city, self.there.last()?.as_ref()?))
    }

    /// Is the sun up? `None` while nobody knows where this PC is.
    pub fn daylight(&self, settings: &Settings) -> Option<bool> {
        let (city, local) = self.sun_city(settings)?;
        let now = f64::from(local.minutes);
        Some(match sun(city.place, local.date, f64::from(local.offset)) {
            Sun::Rises(rise, set) => (rise..set).contains(&now),
            Sun::AlwaysUp => true,
            Sun::AlwaysDown => false,
        })
    }

    /// When the sun rises and sets, and where it is.
    fn sun(&self, canvas: &mut Canvas, settings: &Settings) {
        let palette = canvas.palette;
        let title = canvas.at(16.0, 11.0, SMALL - 32.0, 18.0);
        let Some((city, local)) = self.sun_city(settings) else {
            canvas.text("title", title, "Sun", 12.5, true, Align::Left, palette.text);
            let place = canvas.at(16.0, 34.0, SMALL - 32.0, 16.0);
            let text = "Write a large city near you into the settings.";
            canvas.paragraph("help", place, text, 11.5, 3, palette.muted);
            return;
        };
        canvas.text("title", title, city.name, 12.5, true, Align::Left, palette.text);
        let now = f64::from(local.minutes);
        let (rise, set) = match sun(city.place, local.date, f64::from(local.offset)) {
            Sun::Rises(rise, set) => (rise, set),
            other => {
                let place = canvas.at(16.0, 48.0, SMALL - 32.0, 20.0);
                let up = other == Sun::AlwaysUp;
                let text =
                    if up { "The sun doesn't set today" } else { "The sun stays down today" };
                canvas.text("words", place, text, 12.0, false, Align::Left, palette.muted);
                return;
            }
        };
        // Dots along its way over the sky. The part behind it is brighter.
        let done = (now - rise) / (set - rise);
        let at = |part: f64| {
            let turn = part * std::f64::consts::PI;
            let x = 22.0 + part * f64::from(SMALL - 44.0);
            (x as f32, (90.0 - 46.0 * turn.sin()) as f32)
        };
        const DOTS: u32 = 17;
        for dot in 0..=DOTS {
            let part = f64::from(dot) / f64::from(DOTS);
            let (x, y) = at(part);
            let color = if part <= done { palette.accent } else { palette.text.alpha(0.25) };
            let place = canvas.at(x - 1.5, y - 1.5, 3.0, 3.0);
            canvas.fill(("dot", dot), place, 1.5, color);
        }
        let line = canvas.at(16.0, 91.5, SMALL - 32.0, 1.0);
        canvas.fill("ground", line, 0.5, palette.text.alpha(0.16));
        if (0.0..=1.0).contains(&done) {
            let (x, y) = at(done);
            let place = canvas.at(x - 7.0, y - 7.0, 14.0, 14.0);
            canvas.fill("sun", place, 7.0, palette.accent);
        }
        let below = canvas.at(16.0, 98.0, SMALL - 32.0, 20.0);
        // Windows writes something like AM or PM after the time, or nothing.
        let twelve = local.time.contains(char::is_alphabetic);
        let (up, down) = (written(rise, twelve), written(set, twelve));
        canvas.text("up", below, &up, 12.0, true, Align::Left, palette.text);
        canvas.text("down", below, &down, 12.0, true, Align::Right, palette.text);
    }
}

/// The cities of the settings. `None` for a name that isn't in the list.
fn world(settings: &Settings) -> impl Iterator<Item = Option<&'static City>> + '_ {
    settings.cities.iter().take(MOST_CITIES).map(|name| cities::by_name(name))
}

/// How far a clock is from the PC's own.
fn apart(there: &Local, here: &Local) -> String {
    let minutes = there.offset - here.offset;
    let sign = if minutes < 0 { "-" } else { "+" };
    let hours = match (minutes.abs() / 60, minutes.abs() % 60) {
        (0, 0) => "Same time".into(),
        (hours, 0) => format!("{sign}{hours} h"),
        (hours, rest) => format!("{sign}{hours}:{rest:02} h"),
    };
    match there.date.cmp(&here.date) {
        std::cmp::Ordering::Less => format!("Yesterday, {hours}"),
        std::cmp::Ordering::Equal => hours,
        std::cmp::Ordering::Greater => format!("Tomorrow, {hours}"),
    }
}

/// Minutes since midnight as a time.
fn written(minutes: f64, twelve: bool) -> String {
    let minutes = (minutes.round() as i64).rem_euclid(1440);
    let (hour, minute) = (minutes / 60, minutes % 60);
    if !twelve {
        return format!("{hour:02}:{minute:02}");
    }
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
}

fn big_clock(canvas: &mut Canvas, clock: &ClockText) {
    let palette = canvas.palette;
    let time = canvas.at(24.0, 14.0, WIDE - 48.0, 58.0);
    canvas.text("time", time, &clock.time, 46.0, true, Align::Left, palette.text);
    let today = clock.today;
    let day = DAYS[usize::from(today.weekday())];
    let month = MONTHS[usize::from(today.month) - 1];
    let words = format!("{day}, {} {month}", today.day);
    let date = canvas.at(25.0, 76.0, WIDE - 50.0, 22.0);
    canvas.text("date", date, &words, 15.0, false, Align::Left, palette.muted);
}

fn month(canvas: &mut Canvas, clock: &ClockText) {
    let palette = canvas.palette;
    let cell = (SMALL - 24.0) / 7.0;
    let name = MONTHS[usize::from(clock.today.month) - 1];
    let title = canvas.at(17.0, 11.0, SMALL - 32.0, 18.0);
    canvas.text("title", title, name, 12.5, true, Align::Left, palette.text);
    for column in 0..7u8 {
        let name = WEEKDAYS[usize::from((clock.first_weekday + column) % 7)];
        let place = canvas.at(12.0 + f32::from(column) * cell, 34.0, cell, 16.0);
        canvas.text(("weekday", column), place, name, 9.5, false, Align::Center, palette.muted);
    }
    for (index, day) in clock.today.weeks(clock.first_weekday).into_iter().enumerate() {
        if day.month != clock.today.month {
            continue;
        }
        let (column, row) = ((index % 7) as f32, (index / 7) as f32);
        let place = canvas.at(12.0 + column * cell, 51.0 + row * 20.0, cell, 19.0);
        let today = day == clock.today;
        if today {
            canvas.fill("today", place.centered(19.0, 19.0), 9.5, palette.accent);
        }
        let color = if today { palette.on_accent } else { palette.text };
        let text = day.day.to_string();
        canvas.text(("day", index), place, &text, 10.5, today, Align::Center, color);
    }
}

fn sky(canvas: &mut Canvas, weather: &Result<Weather, String>) {
    let palette = canvas.palette;
    let left = Align::Left;
    let weather = match weather {
        Ok(weather) => weather,
        Err(why) => {
            let title = canvas.at(16.0, 11.0, SMALL - 32.0, 18.0);
            canvas.text("title", title, "Weather", 12.5, true, left, palette.text);
            let place = canvas.at(16.0, 34.0, SMALL - 32.0, 16.0);
            canvas.paragraph("why", place, why, 11.5, 4, palette.muted);
            return;
        }
    };
    let (glyph, words) = weather.sky();
    let title = canvas.at(16.0, 11.0, SMALL - 32.0, 18.0);
    canvas.text("title", title, &weather.place, 12.5, true, left, palette.text);
    let now = canvas.at(16.0, 34.0, 90.0, 42.0);
    canvas.text("degrees", now, &weather.now(), 32.0, true, left, palette.text);
    let sign = canvas.at(SMALL - 54.0, 36.0, 38.0, 38.0);
    canvas.glyph("sky", sign, glyph, palette.accent);
    let upper = canvas.at(16.0, 82.0, SMALL - 32.0, 18.0);
    canvas.text("words", upper, words, 12.5, true, left, palette.text);
    let lower = canvas.at(16.0, 100.0, SMALL - 32.0, 17.0);
    canvas.text("range", lower, &weather.range(), 11.5, false, left, palette.muted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::Date;
    use crate::frame::Estimate;

    const AREA: Area = Area { left: 0.0, right: 1536.0, top: 34.0, bottom: 960.0, owned: false };

    fn local(day: u8, minutes: u16, offset: i32) -> Local {
        let date = Date::new(2026, 12, day);
        let zone = "GMT Standard Time".into();
        Local { zone, time: "17:03".into(), date, minutes, offset }
    }

    fn nodes(desk: &Desk, settings: &Settings, area: Area) -> Vec<Node> {
        let palette = Palette::sample(true);
        let clock = ClockText { today: Date::new(2026, 12, 26), ..Default::default() };
        let weather = Ok(Weather::default());
        desk.nodes(settings, &clock, Some(&weather), area, &palette, &Estimate)
    }

    fn cards(nodes: &[Node]) -> Vec<DipRect> {
        let glass = nodes.iter().filter(|n| matches!(n.content, Content::Glass(_)));
        glass.map(|n| n.rect).collect()
    }

    #[test]
    fn differences_are_easy_to_read() {
        let here = local(26, 1023, 0);
        assert_eq!(apart(&here, &here), "Same time");
        assert_eq!(apart(&local(27, 123, 540), &here), "Tomorrow, +9 h");
        assert_eq!(apart(&local(26, 723, -300), &here), "-5 h");
        assert_eq!(apart(&local(26, 1353, 330), &here), "+5:30 h");
        assert_eq!(apart(&local(25, 1383, -1080), &here), "Yesterday, -18 h");
    }

    #[test]
    fn times_are_written_like_the_clock() {
        assert_eq!(written(483.4, false), "08:03");
        assert_eq!(written(483.4, true), "8:03 AM");
        assert_eq!(written(0.0, true), "12:00 AM");
        assert_eq!(written(720.0, true), "12:00 PM");
        // The sun sets after midnight in the far north.
        assert_eq!(written(1455.0, false), "00:15");
    }

    #[test]
    fn cards_stay_apart_and_on_the_screen() {
        let mut desk = Desk::default();
        let settings = Settings { weather: true, ..Default::default() };
        desk.set(vec![Some(local(26, 1023, 0)); 5]);
        for side in [DeskSide::Left, DeskSide::Right] {
            let settings = Settings { widget_side: side, ..settings.clone() };
            let nodes = nodes(&desk, &settings, AREA);
            let cards = cards(&nodes);
            assert_eq!(cards.len(), 5);
            for (index, a) in cards.iter().enumerate() {
                assert!(a.x >= 0.0 && a.x + a.width <= 1536.0 && a.y > 34.0);
                for b in &cards[..index] {
                    let apart = a.x >= b.x + b.width || b.x >= a.x + a.width;
                    assert!(apart || a.y >= b.y + b.height, "{a:?} {b:?}");
                }
            }
            let inside = |n: &Node| {
                cards.iter().any(|c| {
                    let r = n.rect;
                    r.x >= c.x
                        && r.y >= c.y
                        && r.x + r.width <= c.x + c.width + 0.5
                        && r.y + r.height <= c.y + c.height + 0.5
                })
            };
            for node in &nodes {
                assert!(inside(node), "{node:?}");
            }
            let mut ids: Vec<_> = nodes.iter().map(|n| n.id).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), nodes.len());
        }
        let low = Area { bottom: 390.0, ..AREA };
        assert_eq!(cards(&nodes(&desk, &settings, low)).len(), 3);
    }

    #[test]
    fn it_only_asks_for_times_that_are_shown() {
        let mut settings = Settings { sun_place: "tokyo".into(), ..Default::default() };
        settings.cities = vec!["Paris".into(), "Atlantis".into()];
        let zones = ["", "Romance Standard Time", "?", "Tokyo Standard Time"];
        assert_eq!(Desk::wants(&settings).unwrap(), zones);
        settings.widgets = false;
        assert_eq!(Desk::wants(&settings), None);
        let settings = Settings { widget_world: false, widget_sun: false, ..Default::default() };
        assert_eq!(Desk::wants(&settings), None);
    }

    #[test]
    fn unknown_places_get_an_answer_too() {
        let mut desk = Desk::default();
        let settings = Settings {
            cities: vec!["Atlantis".into()],
            sun_place: "Atlantis".into(),
            ..Default::default()
        };
        // Before the first answer, and after it.
        for times in [vec![], vec![Some(local(26, 700, 0)), None]] {
            desk.set(times);
            let all = format!("{:?}", nodes(&desk, &settings, AREA));
            assert!(all.contains("Write a large city"));
        }
        assert!(format!("{:?}", nodes(&desk, &settings, AREA)).contains("Not in Cuttlebar's list"));
    }
}
