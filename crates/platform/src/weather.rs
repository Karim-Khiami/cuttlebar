//! The weather from open-meteo.com. It is only asked for after the user has
//! turned the weather on and typed a place.

use std::sync::{Mutex, PoisonError};

use bar_core::weather::{Weather, WeatherWish};
use windows::Data::Json::JsonObject;
use windows::core::{Error, HSTRING};

use crate::{Result, log, net};

const FIND: &str = "geocoding-api.open-meteo.com";
const FORECAST: &str = "api.open-meteo.com";

#[derive(Clone)]
struct Place {
    typed: String,
    name: String,
    latitude: f64,
    longitude: f64,
}

/// The place is looked up once, and then its numbers are enough.
static KNOWN: Mutex<Option<Place>> = Mutex::new(None);

/// Waits for the network, so call it on a thread of its own. The error is
/// written for the panel.
pub fn ask(wish: &WeatherWish) -> std::result::Result<Weather, String> {
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let place = match known.filter(|p| p.typed == wish.place) {
        Some(place) => place,
        None => {
            let found = find(&wish.place).map_err(|why| offline(&why))?;
            let place = found.ok_or_else(|| format!("No place called \"{}\"", wish.place))?;
            *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(place.clone());
            place
        }
    };
    forecast(&place, wish.fahrenheit).map_err(|why| offline(&why))
}

fn offline(why: &str) -> String {
    log::write(&format!("weather: {why}"));
    "The weather can't be reached right now".into()
}

fn find(typed: &str) -> Result<Option<Place>> {
    let path = format!("/v1/search?name={}&count=1&language=en&format=json", escape(typed));
    let answer = get(FIND, &path)?;
    // Without a match, the list is missing.
    let Ok(list) = answer.GetNamedArray(&"results".into()) else { return Ok(None) };
    let read = || {
        let first = list.GetObjectAt(0)?;
        windows::core::Result::Ok(Place {
            typed: typed.into(),
            name: first.GetNamedString(&"name".into())?.to_string_lossy(),
            latitude: first.GetNamedNumber(&"latitude".into())?,
            longitude: first.GetNamedNumber(&"longitude".into())?,
        })
    };
    read().map(Some).map_err(unexpected)
}

fn forecast(place: &Place, fahrenheit: bool) -> Result<Weather> {
    let unit = if fahrenheit { "fahrenheit" } else { "celsius" };
    let path = format!(
        "/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,is_day,weather_code\
         &daily=temperature_2m_max,temperature_2m_min,sunrise,sunset&timezone=auto\
         &forecast_days=1&temperature_unit={unit}",
        place.latitude, place.longitude
    );
    let answer = get(FORECAST, &path)?;
    let read = || {
        let now = answer.GetNamedObject(&"current".into())?;
        let day = answer.GetNamedObject(&"daily".into())?;
        let first = |name: &str| day.GetNamedArray(&name.into())?.GetNumberAt(0);
        // Like `2026-12-26T08:03`.
        let time = |name: &str| {
            let text = day.GetNamedArray(&name.into())?.GetStringAt(0)?.to_string_lossy();
            windows::core::Result::Ok(text.split('T').nth(1).unwrap_or_default().to_string())
        };
        windows::core::Result::Ok(Weather {
            place: place.name.clone(),
            degrees: now.GetNamedNumber(&"temperature_2m".into())?,
            high: first("temperature_2m_max")?,
            low: first("temperature_2m_min")?,
            code: now.GetNamedNumber(&"weather_code".into())? as u32,
            day: now.GetNamedNumber(&"is_day".into())? != 0.0,
            sunrise: time("sunrise")?,
            sunset: time("sunset")?,
        })
    };
    read().map_err(unexpected)
}

fn unexpected(e: Error) -> String {
    format!("the answer looks different than expected: {e}")
}

/// Everything except letters and digits becomes `%20` and the like.
fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => escaped.push(char::from(byte)),
            _ => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

fn get(host: &str, path: &str) -> Result<JsonObject> {
    let body = net::get(host, path, 200_000)?;
    let text = HSTRING::from(String::from_utf8_lossy(&body).as_ref());
    JsonObject::Parse(&text).map_err(unexpected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_for_an_address() {
        assert_eq!(escape("São Paulo & x=1"), "S%C3%A3o%20Paulo%20%26%20x%3D1");
    }

    /// Sends two requests to open-meteo.com about Reykjavik.
    #[test]
    #[ignore = "uses the network"]
    fn the_weather_in_reykjavik() {
        let _com = crate::com::Com::start_free().unwrap();
        let wish = WeatherWish { place: "Reykjavik".into(), fahrenheit: false };
        let weather = ask(&wish).unwrap();
        println!("{weather:?}, {:?}", weather.sky());
        assert!((-40.0..35.0).contains(&weather.degrees) && weather.low <= weather.high);
        assert_eq!((weather.sunrise.len(), weather.sunset.len()), (5, 5));
        let nowhere = WeatherWish { place: "Qzxqzxqzx".into(), fahrenheit: false };
        println!("{:?}", ask(&nowhere).unwrap_err());
    }
}
