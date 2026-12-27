//! The weather from open-meteo.com. This is the only file that sends anything
//! over the network, and it runs only after the user has turned the weather on
//! and typed a place.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use bar_core::weather::{Weather, WeatherWish};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

use crate::{Result, log, wide};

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

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void, what: &str) -> Result<Self> {
        if handle.is_null() {
            return Err(format!("{what}: {}", Error::from_thread()));
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and closed only here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// One encrypted request, without a cookie or a name for this program.
fn get(host: &str, path: &str) -> Result<JsonObject> {
    /// In milliseconds.
    const PATIENCE: i32 = 10_000;
    const MOST: usize = 200_000;
    let (host, path) = (wide(host), wide(path));
    let mut body = Vec::new();
    // SAFETY: the texts end with a zero and live to the end of the function.
    // The handles are dropped in the right order, the request first. Every
    // buffer is passed on with its real size.
    unsafe {
        let nothing = PCWSTR::null();
        let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(nothing, access, nothing, nothing, 0), "WinHTTP")?;
        let _ = WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE);
        let port = INTERNET_DEFAULT_HTTPS_PORT;
        let server = WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0);
        let server = Handle::new(server, "the server")?;
        let request = WinHttpOpenRequest(
            server.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            nothing,
            nothing,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        let request = Handle::new(request, "the request")?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|e| format!("sending: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("no answer: {e}"))?;
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            nothing,
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("the status: {e}"))?;
        if status != 200 {
            return Err(format!("the server says {status}"));
        }
        loop {
            let (mut part, mut read) = ([0u8; 4096], 0);
            WinHttpReadData(request.0, (&raw mut part).cast(), part.len() as u32, &mut read)
                .map_err(|e| format!("reading: {e}"))?;
            body.extend_from_slice(&part[..(read as usize).min(part.len())]);
            if read == 0 || body.len() > MOST {
                break;
            }
        }
    }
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
