//! The panel above the clock: a calendar and the notifications of Windows.

use crate::bar::ClockText;
use crate::canvas::{Canvas, Hit};
use crate::date::{MONTHS, WEEKDAYS};
use crate::frame::{Align, ImageId};
use crate::glyph::Glyph;
use crate::layout::DipRect;
use crate::quick::{Pictures, SystemRequest};
use crate::state::Command;
use crate::weather::{self, Weather};

/// A notification that Windows still keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub id: u32,
    pub app: String,
    /// What to open for this app. Also the name of its picture.
    pub open: Option<String>,
    pub title: String,
    pub text: String,
    /// When it came, like `14:05`.
    pub time: String,
}

pub const WIDTH: f32 = 344.0;
const EDGE: f32 = 16.0;
const CALENDAR: f32 = 274.0;
const HEAD: f32 = 42.0;
const ROW: f32 = 64.0;
const ROWS: usize = 5;

#[derive(Debug, Default)]
pub struct Day {
    /// The calendar's month, counted from today's.
    month: i32,
    /// `None` if Windows doesn't let us see them.
    news: Option<Vec<News>>,
    /// The newest one that the user has seen.
    seen: u32,
    top: usize,
    /// Set while the weather is on.
    pub weather: Option<Result<Weather, String>>,
}

impl Day {
    /// The panel starts with the current month.
    pub fn opened(&mut self) {
        (self.month, self.top) = (0, 0);
        self.look();
    }

    fn look(&mut self) {
        self.seen = self.newest().max(self.seen);
    }

    fn newest(&self) -> u32 {
        self.news.iter().flatten().map(|n| n.id).max().unwrap_or(0)
    }

    pub fn set_news(&mut self, news: Option<Vec<News>>, open: bool) {
        self.news = news;
        self.top = self.top.min(self.list().len().saturating_sub(ROWS));
        if open {
            self.look();
        }
    }

    /// Something came since the panel was open.
    pub fn has_new(&self) -> bool {
        self.newest() > self.seen
    }

    pub fn list(&self) -> &[News] {
        self.news.as_deref().unwrap_or_default()
    }

    pub fn wants(&self) -> Vec<String> {
        self.list().iter().filter_map(|n| n.open.clone()).collect()
    }

    pub fn get(&self, id: u32) -> Option<&News> {
        self.list().iter().find(|n| n.id == id)
    }

    pub fn scroll(&mut self, rows: i32) -> bool {
        let last = self.list().len().saturating_sub(ROWS);
        let top = self.top.saturating_add_signed(-rows as isize).min(last);
        std::mem::replace(&mut self.top, top) != top
    }

    pub fn act(&mut self, hit: &Hit) -> Vec<Command> {
        match hit {
            Hit::Month(step) => self.month = (self.month + step).clamp(-1200, 1200),
            Hit::ThisMonth => self.month = 0,
            Hit::Dismiss(id) => return self.dismiss(vec![*id]),
            Hit::DismissAll => {
                let all = self.news.iter().flatten().map(|n| n.id).collect();
                self.top = 0;
                return self.dismiss(all);
            }
            _ => {}
        }
        vec![]
    }

    /// They go away at once. The system's answer comes later.
    fn dismiss(&mut self, ids: Vec<u32>) -> Vec<Command> {
        if let Some(news) = &mut self.news {
            news.retain(|n| !ids.contains(&n.id));
        }
        vec![Command::System(SystemRequest::Dismiss(ids))]
    }

    pub fn size(&self, shows_news: bool) -> (f32, f32) {
        let rows = self.list().len().min(ROWS) as f32 * ROW;
        let news = if shows_news { HEAD + rows + 8.0 } else { 0.0 };
        (WIDTH, self.above() + CALENDAR + news)
    }

    /// Height of the weather above the calendar.
    fn above(&self) -> f32 {
        if self.weather.is_some() { weather::HEIGHT } else { 0.0 }
    }

    pub fn panel(
        &self,
        canvas: &mut Canvas,
        clock: &ClockText,
        pictures: &Pictures,
        shows_news: bool,
    ) {
        if let Some(weather) = &self.weather {
            weather::row(canvas, WIDTH, weather);
            let place = canvas.at(EDGE + 4.0, weather::HEIGHT - 1.0, WIDTH - 2.0 * EDGE - 8.0, 1.0);
            canvas.fill("weather line", place, 0.5, canvas.palette.text.alpha(0.12));
        }
        // The rest is placed as if it began at the top.
        let whole = canvas.rect;
        canvas.rect.y += self.above();
        self.calendar(canvas, clock);
        if shows_news {
            self.news(canvas, pictures);
        }
        canvas.rect = whole;
    }

    fn calendar(&self, canvas: &mut Canvas, clock: &ClockText) {
        let palette = canvas.palette;
        let month = clock.today.month_after(self.month);
        let cell = (WIDTH - 2.0 * EDGE) / 7.0;
        let title = format!("{} {}", MONTHS[usize::from(month.month) - 1], month.year);
        let place = canvas.at(EDGE + 10.0, 16.0, 5.0 * cell - 10.0, 30.0);
        canvas.text("month", place, &title, 15.0, true, Align::Left, palette.text);
        if self.month != 0 {
            canvas.hit(place, Hit::ThisMonth);
        }
        let back = canvas.at(EDGE + 5.0 * cell + 7.0, 16.0, 30.0, 30.0);
        canvas.button(Hit::Month(-1), back, Glyph::Left, true);
        let forward = canvas.at(EDGE + 6.0 * cell + 7.0, 16.0, 30.0, 30.0);
        canvas.button(Hit::Month(1), forward, Glyph::Right, true);

        for column in 0..7u8 {
            let name = WEEKDAYS[usize::from((clock.first_weekday + column) % 7)];
            let place = canvas.at(EDGE + f32::from(column) * cell, 52.0, cell, 18.0);
            let id = ("weekday", column);
            canvas.text(id, place, name, 11.0, false, Align::Center, palette.muted);
        }
        for (index, day) in month.weeks(clock.first_weekday).into_iter().enumerate() {
            let (column, row) = ((index % 7) as f32, (index / 7) as f32);
            let place = canvas.at(EDGE + column * cell, 74.0 + row * 32.0, cell, 31.0);
            let today = day == clock.today;
            if today {
                let round = place.centered(29.0, 29.0);
                canvas.fill("today", round, 14.5, palette.accent);
            }
            let color = match (today, day.month == month.month) {
                (true, _) => palette.on_accent,
                (_, true) => palette.text,
                _ => palette.text.alpha(0.3),
            };
            let id = ("day", index);
            canvas.text(id, place, &day.day.to_string(), 12.5, today, Align::Center, color);
        }
    }

    fn news(&self, canvas: &mut Canvas, pictures: &Pictures) {
        let palette = canvas.palette;
        let line = canvas.at(EDGE + 4.0, CALENDAR - 2.0, WIDTH - 2.0 * EDGE - 8.0, 1.0);
        canvas.fill("line", line, 0.5, palette.text.alpha(0.12));
        let place = canvas.at(EDGE + 10.0, CALENDAR + 2.0, 200.0, HEAD - 4.0);
        let list = self.list();
        let title = match (&self.news, list.is_empty()) {
            (None, _) => "Windows doesn't show its notifications",
            (_, true) => "No notifications",
            _ => "Notifications",
        };
        let bold = !list.is_empty();
        let color = if bold { palette.text } else { palette.muted };
        canvas.text("title", place, title, 13.0, bold, Align::Left, color);
        if self.news.is_none() {
            let chip = canvas.at(WIDTH - EDGE - 72.0, CALENDAR + 7.0, 72.0, 28.0);
            canvas.chip(Hit::Setting("ms-settings:privacy-notifications"), chip, "Allow", false);
        } else if !list.is_empty() {
            let chip = canvas.at(WIDTH - EDGE - 72.0, CALENDAR + 7.0, 72.0, 28.0);
            canvas.chip(Hit::DismissAll, chip, "Clear", false);
        }
        for (row, news) in list.iter().skip(self.top).take(ROWS).enumerate() {
            let y = CALENDAR + HEAD + row as f32 * ROW;
            let place = canvas.at(EDGE - 4.0, y, WIDTH - 2.0 * EDGE + 8.0, ROW - 4.0);
            let (hit, cross) = (Hit::News(news.id), Hit::Dismiss(news.id));
            let over = canvas.is_over(&hit) || canvas.is_over(&cross);
            let lift = palette.lift;
            let back = if over { lift } else { lift.alpha(lift.a * 0.6) };
            canvas.fill(("back", news.id), place, 14.0, back);
            canvas.hit(place, hit);
            let icon = DipRect::new(place.x + 11.0, place.y + 15.0, 30.0, 30.0);
            let image = news.open.as_ref().and_then(|o| pictures.get(o).copied().flatten());
            sign(canvas, news.id, image, icon);
            let left = place.x + 52.0;
            let room = place.width - 52.0 - 12.0;
            let upper = DipRect::new(left, place.y + 8.0, room - 50.0, 20.0);
            let title = if news.title.is_empty() { &news.app } else { &news.title };
            let id = ("news", news.id);
            canvas.text(id, upper, title, 12.5, true, Align::Left, palette.text);
            let lower = DipRect::new(left, place.y + 29.0, room, 20.0);
            let text = if news.text.is_empty() { &news.app } else { &news.text };
            let id = ("text", news.id);
            canvas.text(id, lower, text, 12.0, false, Align::Left, palette.muted);
            if over {
                let place = DipRect::new(place.x + place.width - 32.0, place.y + 6.0, 24.0, 24.0);
                canvas.button(cross, place, Glyph::Cross, true);
            } else {
                let place = DipRect::new(left + room - 50.0, place.y + 8.0, 50.0, 20.0);
                let id = ("time", news.id);
                canvas.text(id, place, &news.time, 11.0, false, Align::Right, palette.muted);
            }
        }
        if list.len() > ROWS {
            let whole = ROWS as f32 * ROW - 8.0;
            let y = CALENDAR + HEAD + whole * self.top as f32 / list.len() as f32;
            let bar = canvas.at(WIDTH - 7.0, y, 4.0, whole * ROWS as f32 / list.len() as f32);
            canvas.fill("scroll bar", bar, 2.0, palette.text.alpha(0.22));
        }
    }
}

fn sign(canvas: &mut Canvas, id: u32, image: Option<ImageId>, place: DipRect) {
    match image {
        Some(image) => canvas.cover(("sign", id), place, image, 0.0),
        None => {
            let color = canvas.palette.muted;
            canvas.glyph(("bell", id), place.centered(22.0, 22.0), Glyph::Bell, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Touch;
    use crate::color::Palette;
    use crate::date::Date;
    use crate::frame::Estimate;

    fn news(id: u32) -> News {
        News {
            id,
            app: "Mail".into(),
            open: None,
            title: format!("Message {id}"),
            text: "Hello".into(),
            time: "9:00".into(),
        }
    }

    #[test]
    fn the_dot_shows_only_news_that_nobody_saw() {
        let mut day = Day::default();
        day.set_news(Some(vec![news(3), news(4)]), false);
        assert!(day.has_new());
        day.opened();
        assert!(!day.has_new());
        day.set_news(Some(vec![news(4)]), false);
        assert!(!day.has_new());
        day.set_news(Some(vec![news(4), news(5)]), false);
        assert!(day.has_new());
        day.set_news(Some(vec![news(4), news(5), news(6)]), true);
        assert!(!day.has_new(), "the panel is open");
    }

    #[test]
    fn dismissed_ones_go_away_at_once() {
        let mut day = Day::default();
        day.set_news(Some((1..=9).map(news).collect()), false);
        assert!(day.scroll(-9));
        assert_eq!(day.top, 4);
        let one = day.act(&Hit::Dismiss(4));
        assert_eq!(one, [Command::System(SystemRequest::Dismiss(vec![4]))]);
        assert_eq!(day.list().len(), 8);
        day.act(&Hit::DismissAll);
        assert!(day.list().is_empty());
    }

    #[test]
    fn everything_fits() {
        let palette = Palette::sample(false);
        let clock = ClockText { today: Date::new(2026, 8, 31), ..Default::default() };
        let mut day = Day::default();
        for list in [None, Some(vec![]), Some((1..=9).map(news).collect())] {
            day.set_news(list, false);
            day.weather = day.news.is_none().then(|| Err("No answer".into()));
            for shows in [true, false] {
                let (width, height) = day.size(shows);
                let rect = DipRect::new(10.0, 10.0, width, height);
                let mut canvas =
                    Canvas::new("panel", rect, None, &palette, &Estimate, Touch::default());
                day.panel(&mut canvas, &clock, &Pictures::new(), shows);
                for node in &canvas.nodes {
                    let bottom = node.rect.y + node.rect.height;
                    assert!(bottom <= rect.y + height + 0.1, "{node:?}");
                }
            }
        }
    }
}
