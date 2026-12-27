//! Cities for the world clock, and when the sun rises there. All of it is
//! calculated on this PC, so nothing has to be asked on the internet.

use crate::date::Date;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct City {
    pub name: &'static str,
    /// Windows' name for its time zone.
    pub zone: &'static str,
    /// In degrees, positive to the north and to the east.
    pub place: (f64, f64),
}

/// The local time somewhere, as Windows calculates it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Local {
    pub zone: String,
    /// Written the way the user has chosen in Windows.
    pub time: String,
    pub date: Date,
    /// Since midnight.
    pub minutes: u16,
    /// Minutes that this clock is ahead of UTC.
    pub offset: i32,
}

const fn city(name: &'static str, zone: &'static str, north: f64, east: f64) -> City {
    City { name, zone, place: (north, east) }
}

/// For a time zone, the first city in the list stands for it.
pub const CITIES: &[City] = &[
    city("Honolulu", "Hawaiian Standard Time", 21.31, -157.86),
    city("Anchorage", "Alaskan Standard Time", 61.22, -149.90),
    city("Los Angeles", "Pacific Standard Time", 34.05, -118.24),
    city("San Francisco", "Pacific Standard Time", 37.77, -122.42),
    city("Seattle", "Pacific Standard Time", 47.61, -122.33),
    city("Vancouver", "Pacific Standard Time", 49.28, -123.12),
    city("Phoenix", "US Mountain Standard Time", 33.45, -112.07),
    city("Denver", "Mountain Standard Time", 39.74, -104.99),
    city("Chicago", "Central Standard Time", 41.88, -87.63),
    city("Houston", "Central Standard Time", 29.76, -95.37),
    city("Mexico City", "Central Standard Time (Mexico)", 19.43, -99.13),
    city("New York", "Eastern Standard Time", 40.71, -74.01),
    city("Boston", "Eastern Standard Time", 42.36, -71.06),
    city("Miami", "Eastern Standard Time", 25.76, -80.19),
    city("Toronto", "Eastern Standard Time", 43.65, -79.38),
    city("Montreal", "Eastern Standard Time", 45.50, -73.57),
    city("Bogota", "SA Pacific Standard Time", 4.71, -74.07),
    city("Lima", "SA Pacific Standard Time", -12.05, -77.04),
    city("Halifax", "Atlantic Standard Time", 44.65, -63.58),
    city("Santiago", "Pacific SA Standard Time", -33.45, -70.67),
    city("Buenos Aires", "Argentina Standard Time", -34.60, -58.38),
    city("Sao Paulo", "E. South America Standard Time", -23.55, -46.63),
    city("Reykjavik", "Greenwich Standard Time", 64.15, -21.94),
    city("London", "GMT Standard Time", 51.51, -0.13),
    city("Dublin", "GMT Standard Time", 53.35, -6.26),
    city("Lisbon", "GMT Standard Time", 38.72, -9.14),
    city("Casablanca", "Morocco Standard Time", 33.57, -7.59),
    city("Lagos", "W. Central Africa Standard Time", 6.52, 3.38),
    city("Algiers", "W. Central Africa Standard Time", 36.75, 3.06),
    city("Berlin", "W. Europe Standard Time", 52.52, 13.40),
    city("Amsterdam", "W. Europe Standard Time", 52.37, 4.90),
    city("Rome", "W. Europe Standard Time", 41.90, 12.50),
    city("Stockholm", "W. Europe Standard Time", 59.33, 18.07),
    city("Vienna", "W. Europe Standard Time", 48.21, 16.37),
    city("Zurich", "W. Europe Standard Time", 47.38, 8.54),
    city("Paris", "Romance Standard Time", 48.86, 2.35),
    city("Madrid", "Romance Standard Time", 40.42, -3.70),
    city("Brussels", "Romance Standard Time", 50.85, 4.35),
    city("Prague", "Central Europe Standard Time", 50.08, 14.44),
    city("Budapest", "Central Europe Standard Time", 47.50, 19.04),
    city("Warsaw", "Central European Standard Time", 52.23, 21.01),
    city("Athens", "GTB Standard Time", 37.98, 23.73),
    city("Kyiv", "FLE Standard Time", 50.45, 30.52),
    city("Helsinki", "FLE Standard Time", 60.17, 24.94),
    city("Cairo", "Egypt Standard Time", 30.04, 31.24),
    city("Beirut", "Middle East Standard Time", 33.89, 35.50),
    city("Jerusalem", "Israel Standard Time", 31.77, 35.22),
    city("Amman", "Jordan Standard Time", 31.95, 35.93),
    city("Damascus", "Syria Standard Time", 33.51, 36.29),
    city("Johannesburg", "South Africa Standard Time", -26.20, 28.05),
    city("Istanbul", "Turkey Standard Time", 41.01, 28.98),
    city("Riyadh", "Arab Standard Time", 24.71, 46.68),
    city("Kuwait City", "Arab Standard Time", 29.38, 47.99),
    city("Doha", "Arab Standard Time", 25.29, 51.53),
    city("Baghdad", "Arabic Standard Time", 33.31, 44.37),
    city("Nairobi", "E. Africa Standard Time", -1.29, 36.82),
    city("Moscow", "Russian Standard Time", 55.76, 37.62),
    city("Tehran", "Iran Standard Time", 35.69, 51.39),
    city("Dubai", "Arabian Standard Time", 25.20, 55.27),
    city("Abu Dhabi", "Arabian Standard Time", 24.45, 54.38),
    city("Kabul", "Afghanistan Standard Time", 34.56, 69.21),
    city("Karachi", "Pakistan Standard Time", 24.86, 67.00),
    city("Mumbai", "India Standard Time", 19.08, 72.88),
    city("Delhi", "India Standard Time", 28.61, 77.21),
    city("Kathmandu", "Nepal Standard Time", 27.72, 85.32),
    city("Dhaka", "Bangladesh Standard Time", 23.81, 90.41),
    city("Bangkok", "SE Asia Standard Time", 13.76, 100.50),
    city("Jakarta", "SE Asia Standard Time", -6.21, 106.85),
    city("Hanoi", "SE Asia Standard Time", 21.03, 105.85),
    city("Beijing", "China Standard Time", 39.90, 116.41),
    city("Shanghai", "China Standard Time", 31.23, 121.47),
    city("Hong Kong", "China Standard Time", 22.32, 114.17),
    city("Singapore", "Singapore Standard Time", 1.35, 103.82),
    city("Kuala Lumpur", "Singapore Standard Time", 3.139, 101.69),
    city("Manila", "Singapore Standard Time", 14.60, 120.98),
    city("Taipei", "Taipei Standard Time", 25.03, 121.57),
    city("Perth", "W. Australia Standard Time", -31.95, 115.86),
    city("Seoul", "Korea Standard Time", 37.57, 126.98),
    city("Tokyo", "Tokyo Standard Time", 35.68, 139.69),
    city("Osaka", "Tokyo Standard Time", 34.69, 135.50),
    city("Adelaide", "Cen. Australia Standard Time", -34.93, 138.60),
    city("Brisbane", "E. Australia Standard Time", -27.47, 153.03),
    city("Sydney", "AUS Eastern Standard Time", -33.87, 151.21),
    city("Melbourne", "AUS Eastern Standard Time", -37.81, 144.96),
    city("Auckland", "New Zealand Standard Time", -36.85, 174.76),
];

pub fn by_name(name: &str) -> Option<&'static City> {
    CITIES.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim()))
}

pub fn by_zone(zone: &str) -> Option<&'static City> {
    CITIES.iter().find(|c| c.zone == zone)
}

/// Minutes since local midnight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sun {
    Rises(f64, f64),
    /// Summer near a pole, and winter there.
    AlwaysUp,
    AlwaysDown,
}

/// `offset` is what the local clock is ahead of UTC, in minutes. The formulas
/// are the usual approximation, good to about two minutes.
pub fn sun((north, east): (f64, f64), date: Date, offset: f64) -> Sun {
    // Days since noon of 1 January 2000 in UTC, at noon of the place itself.
    let noon = (date.number() - Date::new(2000, 1, 1).number()) as f64;
    let day = noon - east / 360.0;
    let sine = |degrees: f64| degrees.to_radians().sin();
    // How far the earth is on its way around the sun, and what its path, which
    // isn't quite a circle, adds to that.
    let mean = (357.5291 + 0.985_600_28 * day).rem_euclid(360.0);
    let extra = 1.9148 * sine(mean) + 0.02 * sine(2.0 * mean) + 0.0003 * sine(3.0 * mean);
    let way = mean + extra + 180.0 + 102.9372;
    let highest = day + 0.0053 * sine(mean) - 0.0069 * sine(2.0 * way);

    let height = (sine(way) * sine(23.4397)).asin();
    let north = north.to_radians();
    // The upper edge of the sun, seen through the air, is there a bit before
    // its middle.
    let turn = (sine(-0.833) - north.sin() * height.sin()) / (north.cos() * height.cos());
    if turn <= -1.0 {
        return Sun::AlwaysUp;
    }
    if turn >= 1.0 {
        return Sun::AlwaysDown;
    }
    let half = turn.acos().to_degrees() / 360.0;
    let minutes = |at: f64| (at - noon) * 1440.0 + 720.0 + offset;
    Sun::Rises(minutes(highest - half), minutes(highest + half))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(name: &str, date: Date, offset: f64) -> (f64, f64) {
        match sun(by_name(name).unwrap().place, date, offset) {
            Sun::Rises(up, down) => (up, down),
            other => panic!("{name}: {other:?}"),
        }
    }

    #[test]
    fn the_sun_is_on_time() {
        let near = |time: f64, hour: u32, minute: u32| {
            let wanted = f64::from(hour * 60 + minute);
            assert!((time - wanted).abs() <= 4.0, "{time} instead of {wanted}");
        };
        // The weather service said 11:22 and 15:33 for this day.
        let (up, down) = times("Reykjavik", Date::new(2026, 12, 26), 0.0);
        near(up, 11, 22);
        near(down, 15, 33);
        // Day and night are about equal, and the sun is a bit late in March.
        let (up, down) = times("Nairobi", Date::new(2026, 3, 20), 180.0);
        near(up, 6, 36);
        near(down, 18, 43);
        let (up, down) = times("Sydney", Date::new(2026, 12, 21), 660.0);
        assert!(down - up > 14.0 * 60.0, "summer in the south: {up} {down}");
    }

    #[test]
    fn near_the_poles_it_stays_up_or_down() {
        let far = (78.2, 15.6);
        assert_eq!(sun(far, Date::new(2026, 6, 21), 120.0), Sun::AlwaysUp);
        assert_eq!(sun(far, Date::new(2026, 12, 21), 60.0), Sun::AlwaysDown);
    }

    #[test]
    fn names_are_found_and_there_is_only_one_of_each() {
        assert_eq!(by_name(" new york ").unwrap().zone, "Eastern Standard Time");
        assert_eq!(by_name("Atlantis"), None);
        for (index, city) in CITIES.iter().enumerate() {
            assert!(CITIES[..index].iter().all(|c| c.name != city.name), "{}", city.name);
            assert!(city.place.0.abs() < 66.0 && city.place.1.abs() <= 180.0);
        }
    }
}
