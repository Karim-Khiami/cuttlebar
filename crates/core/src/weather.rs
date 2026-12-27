//! The weather, if the user has turned it on.

use crate::canvas::Canvas;
use crate::frame::Align;
use crate::glyph::Glyph;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Weather {
    pub place: String,
    /// In the unit that the user has chosen.
    pub degrees: f64,
    pub high: f64,
    pub low: f64,
    /// A number of the World Meteorological Organization.
    pub code: u32,
    pub day: bool,
    /// Like `08:03`.
    pub sunrise: String,
    pub sunset: String,
}

/// What the weather service has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherWish {
    pub place: String,
    pub fahrenheit: bool,
}

/// Minutes between two questions.
pub const PAUSE: u32 = 30;
pub const HEIGHT: f32 = 62.0;

impl Weather {
    /// The groups are from the table in Open-Meteo's documentation.
    pub fn sky(&self) -> (Glyph, &'static str) {
        match self.code {
            0 | 1 if self.day => (Glyph::Sun, "Clear"),
            0 | 1 => (Glyph::Moon, "Clear"),
            2 => (Glyph::Cloud, "Partly cloudy"),
            3 => (Glyph::Cloud, "Cloudy"),
            45 | 48 => (Glyph::Fog, "Fog"),
            51..=57 => (Glyph::Rain, "Drizzle"),
            61..=67 | 80..=82 => (Glyph::Rain, "Rain"),
            71..=77 | 85 | 86 => (Glyph::Snow, "Snow"),
            95..=99 => (Glyph::Storm, "Thunderstorm"),
            _ => (Glyph::Cloud, "Unknown"),
        }
    }

    pub fn now(&self) -> String {
        format!("{}°", round(self.degrees))
    }

    pub fn range(&self) -> String {
        format!("{}° to {}°", round(self.low), round(self.high))
    }
}

/// Without "-0".
fn round(degrees: f64) -> i32 {
    degrees.round() as i32
}

/// A row above the calendar. `Err` says why there is nothing to show.
pub fn row(canvas: &mut Canvas, width: f32, weather: &Result<Weather, String>) {
    let palette = canvas.palette;
    let (left, right) = (Align::Left, Align::Right);
    let weather = match weather {
        Ok(weather) => weather,
        Err(why) => {
            let place = canvas.at(26.0, 14.0, width - 52.0, 40.0);
            canvas.text("no weather", place, why, 12.5, false, left, palette.muted);
            return;
        }
    };
    let (glyph, sky) = weather.sky();
    let sign = canvas.at(24.0, 17.0, 32.0, 32.0);
    canvas.glyph("sky", sign, glyph, palette.accent);
    let now = canvas.at(66.0, 14.0, 70.0, 38.0);
    canvas.text("degrees", now, &weather.now(), 24.0, true, left, palette.text);
    let room = width - 136.0 - 24.0;
    let upper = canvas.at(136.0, 15.0, room, 19.0);
    canvas.text("weather", upper, sky, 13.0, true, right, palette.text);
    let below = canvas.at(136.0, 34.0, room, 17.0);
    let text = format!("{}, {}", weather.place, weather.range());
    canvas.text("place", below, &text, 11.5, false, right, palette.muted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_become_words() {
        let weather = |code, day| Weather { code, day, ..Default::default() };
        assert_eq!(weather(0, true).sky(), (Glyph::Sun, "Clear"));
        assert_eq!(weather(0, false).sky(), (Glyph::Moon, "Clear"));
        assert_eq!(weather(63, true).sky().1, "Rain");
        assert_eq!(weather(86, true).sky().1, "Snow");
        assert_eq!(weather(96, true).sky().1, "Thunderstorm");
    }

    #[test]
    fn degrees_are_whole_numbers() {
        let weather = Weather { degrees: -0.4, low: -3.6, high: 2.5, ..Default::default() };
        assert_eq!((weather.now().as_str(), weather.range().as_str()), ("0°", "-4° to 3°"));
    }
}
