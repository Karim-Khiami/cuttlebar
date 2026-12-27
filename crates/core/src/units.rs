//! Units for the search field, such as `10 km in miles`, `72 f` or
//! `5 ft 10 in to cm`.

use crate::math;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Length,
    Weight,
    /// Doesn't start at zero, so it has formulas of its own.
    Heat,
    Volume,
    Speed,
    Area,
    Data,
    Time,
}

struct Unit {
    /// The first one is shown. What people type is made lower case before it is
    /// compared, so a name with a capital letter is only for showing.
    names: &'static [&'static str],
    of: Of,
    /// How many meters, kilograms, liters, meters per second, square meters,
    /// bytes or seconds it has.
    size: f64,
    /// What it becomes when nobody says so.
    pair: Option<&'static str>,
}

const fn unit(
    names: &'static [&'static str],
    of: Of,
    size: f64,
    pair: Option<&'static str>,
) -> Unit {
    Unit { names, of, size, pair }
}

/// Inches, pounds, gallons and miles are defined by the metric units, so these
/// numbers are exact.
#[rustfmt::skip]
const UNITS: &[Unit] = &[
    unit(&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], Of::Length, 0.001, Some("in")),
    unit(&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], Of::Length, 0.01, Some("in")),
    unit(&["m", "meter", "meters", "metre", "metres"], Of::Length, 1.0, Some("ft")),
    unit(&["km", "kilometer", "kilometers", "kilometre", "kilometres"], Of::Length, 1000.0, Some("mi")),
    unit(&["in", "inch", "inches"], Of::Length, 0.0254, Some("cm")),
    unit(&["ft", "foot", "feet"], Of::Length, 0.3048, Some("m")),
    unit(&["yd", "yard", "yards"], Of::Length, 0.9144, Some("m")),
    unit(&["mi", "mile", "miles"], Of::Length, 1609.344, Some("km")),
    unit(&["nmi", "nautical mile", "nautical miles"], Of::Length, 1852.0, Some("km")),
    unit(&["mg", "milligram", "milligrams"], Of::Weight, 1e-6, Some("g")),
    unit(&["g", "gram", "grams"], Of::Weight, 0.001, Some("oz")),
    unit(&["kg", "kilo", "kilos", "kilogram", "kilograms"], Of::Weight, 1.0, Some("lb")),
    unit(&["t", "ton", "tons", "tonne", "tonnes"], Of::Weight, 1000.0, Some("lb")),
    unit(&["oz", "ounce", "ounces"], Of::Weight, 0.028_349_523_125, Some("g")),
    unit(&["lb", "lbs", "pound", "pounds"], Of::Weight, 0.453_592_37, Some("kg")),
    unit(&["st", "stone"], Of::Weight, 6.350_293_18, Some("kg")),
    unit(&["°C", "°c", "c", "celsius"], Of::Heat, 0.0, Some("f")),
    unit(&["°F", "°f", "f", "fahrenheit"], Of::Heat, 0.0, Some("c")),
    unit(&["K", "k", "kelvin"], Of::Heat, 0.0, None),
    unit(&["ml", "milliliter", "milliliters", "millilitre", "millilitres"], Of::Volume, 0.001, Some("fl oz")),
    unit(&["l", "liter", "liters", "litre", "litres"], Of::Volume, 1.0, Some("gal")),
    unit(&["tsp", "teaspoon", "teaspoons"], Of::Volume, 0.004_928_921_593_75, Some("ml")),
    unit(&["tbsp", "tablespoon", "tablespoons"], Of::Volume, 0.014_786_764_781_25, Some("ml")),
    unit(&["fl oz", "floz", "fluid ounce", "fluid ounces"], Of::Volume, 0.029_573_529_562_5, Some("ml")),
    unit(&["cups", "cup"], Of::Volume, 0.236_588_236_5, Some("ml")),
    unit(&["pt", "pint", "pints"], Of::Volume, 0.473_176_473, Some("l")),
    unit(&["qt", "quart", "quarts"], Of::Volume, 0.946_352_946, Some("l")),
    unit(&["gal", "gallon", "gallons"], Of::Volume, 3.785_411_784, Some("l")),
    unit(&["km/h", "kmh", "kph"], Of::Speed, 1.0 / 3.6, Some("mph")),
    unit(&["mph"], Of::Speed, 0.447_04, Some("km/h")),
    unit(&["m/s"], Of::Speed, 1.0, Some("km/h")),
    unit(&["knots", "knot", "kn"], Of::Speed, 1852.0 / 3600.0, Some("km/h")),
    unit(&["m²", "m2", "sqm", "square meters", "square metres"], Of::Area, 1.0, None),
    unit(&["km²", "km2", "square kilometers", "square kilometres"], Of::Area, 1e6, None),
    unit(&["ha", "hectare", "hectares"], Of::Area, 1e4, None),
    unit(&["ft²", "ft2", "sqft", "sq ft", "square feet"], Of::Area, 0.092_903_04, None),
    unit(&["acres", "acre"], Of::Area, 4_046.856_422_4, None),
    unit(&["mi²", "mi2", "square miles"], Of::Area, 2_589_988.110_336, None),
    unit(&["bytes", "byte"], Of::Data, 1.0, None),
    unit(&["KB", "kb", "kilobyte", "kilobytes"], Of::Data, 1e3, None),
    unit(&["MB", "mb", "megabyte", "megabytes"], Of::Data, 1e6, None),
    unit(&["GB", "gb", "gigabyte", "gigabytes"], Of::Data, 1e9, None),
    unit(&["TB", "tb", "terabyte", "terabytes"], Of::Data, 1e12, None),
    unit(&["KiB", "kib"], Of::Data, 1024.0, None),
    unit(&["MiB", "mib"], Of::Data, 1_048_576.0, None),
    unit(&["GiB", "gib"], Of::Data, 1_073_741_824.0, None),
    unit(&["TiB", "tib"], Of::Data, 1_099_511_627_776.0, None),
    unit(&["ms", "millisecond", "milliseconds"], Of::Time, 0.001, None),
    unit(&["s", "sec", "second", "seconds"], Of::Time, 1.0, None),
    unit(&["min", "minute", "minutes"], Of::Time, 60.0, None),
    unit(&["h", "hr", "hour", "hours"], Of::Time, 3600.0, None),
    unit(&["days", "day"], Of::Time, 86_400.0, None),
    unit(&["weeks", "week"], Of::Time, 604_800.0, None),
    unit(&["years", "year"], Of::Time, 31_557_600.0, None),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// Only the number, for the clipboard.
    pub number: String,
    /// With its unit.
    pub text: String,
}

/// `None` for everything that isn't an amount with a unit.
pub fn convert(text: &str) -> Option<Converted> {
    let text = text.trim().trim_end_matches(['=', '?']).trim_end().to_lowercase();
    if text.len() > 80 || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let asked = [" in ", " to ", " as "]
        .iter()
        .filter_map(|word| text.rfind(word).map(|place| (place, word.len())))
        .max()
        .and_then(|(place, long)| {
            let into = by_name(text[place + long..].trim())?;
            Some((amount(&text[..place])?, into))
        });
    // "7 in" is an amount too, although it has one of those words.
    let ((value, from), into) = match asked {
        Some(found) => found,
        None => {
            let (value, from) = amount(&text)?;
            ((value, from), by_name(from.pair?)?)
        }
    };
    if from.of != into.of || std::ptr::eq(from, into) {
        return None;
    }
    let result = match from.of {
        Of::Heat => from_celsius(to_celsius(value, from), into),
        _ => value * from.size / into.size,
    };
    let number = math::show(result, 6);
    result.is_finite().then(|| Converted { text: format!("{number} {}", into.names[0]), number })
}

fn by_name(name: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.names.contains(&name))
}

fn to_celsius(value: f64, unit: &Unit) -> f64 {
    match unit.names[0] {
        "°F" => (value - 32.0) / 1.8,
        "K" => value - 273.15,
        _ => value,
    }
}

fn from_celsius(value: f64, unit: &Unit) -> f64 {
    match unit.names[0] {
        "°F" => value * 1.8 + 32.0,
        "K" => value + 273.15,
        _ => value,
    }
}

/// `10 km`, `(3+4) kg` or `5 ft 10 in`, which is in feet then.
fn amount(text: &str) -> Option<(f64, &'static Unit)> {
    let text = text.trim();
    let (head, unit) = split_unit(text)?;
    if let Some(value) = math::number_of(head) {
        return Some((value, unit));
    }
    let (before, number) = head.trim_end().rsplit_once(' ')?;
    let (large, first) = amount(before)?;
    let small = math::number_of(number)?;
    let fits = first.of == unit.of && unit.of != Of::Heat && unit.size < first.size;
    fits.then_some((large + small * unit.size / first.size, first))
}

/// The longest unit at the end of the text, and what is before it.
fn split_unit(text: &str) -> Option<(&str, &'static Unit)> {
    let ends = |unit: &'static Unit| {
        unit.names.iter().filter_map(move |name| {
            let head = text.strip_suffix(name)?;
            // "atm" doesn't end with meters.
            let whole = !head.ends_with(|c: char| c.is_alphabetic() || c == '/');
            whole.then_some((name.len(), head, unit))
        })
    };
    let longest = UNITS.iter().flat_map(ends).max_by_key(|(length, ..)| *length)?;
    Some((longest.1, longest.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        for (text, answer) in [
            ("10 km in miles", "6.21371 mi"),
            ("10km to mi", "6.21371 mi"),
            ("26.2 miles in km", "42.1648 km"),
            ("10 in in cm", "25.4 cm"),
            ("7 in", "17.78 cm"),
            ("5 ft 10 in to cm", "177.8 cm"),
            ("5 feet 10 inches", "1.778 m"),
            ("72 f", "22.2222 °C"),
            ("72 f in c", "22.2222 °C"),
            ("-40 °c in °f", "-40 °F"),
            ("0 celsius to kelvin", "273.15 K"),
            ("100 km/h", "62.1371 mph"),
            ("(3+4) kg in g", "7000 g"),
            ("1,5 l in ml", "1500 ml"),
            ("2 cups in ml", "473.176 ml"),
            ("3 fl oz in ml", "88.7206 ml"),
            ("1 gb in mib", "953.674 MiB"),
            ("90 minutes in hours", "1.5 h"),
            ("1 week as hours", "168 h"),
            ("2 acres in m2", "8093.71 m²"),
            ("70 kg?", "154.324 lb"),
        ] {
            assert_eq!(convert(text).map(|c| c.text).as_deref(), Some(answer), "{text}");
        }
        assert_eq!(convert("10 in in cm").unwrap().number, "25.4");
    }

    #[test]
    fn names_and_half_finished_input_are_not_amounts() {
        for text in [
            "",
            "km",
            "10",
            "10 km in",
            "10 km in kg",
            "10 km in km",
            "3d",
            "3d viewer",
            "7-zip",
            "365",
            "2 days",
            "10 atm",
            "10 foo/h",
            "5 c 3 f",
            "windows 11",
            "10 in 5 ft",
        ] {
            assert_eq!(convert(text), None, "{text}");
        }
        assert_eq!(convert(&"1 m ".repeat(60)), None);
    }

    #[test]
    fn every_unit_has_one_meaning_and_a_pair_of_the_same_kind() {
        for (index, unit) in UNITS.iter().enumerate() {
            for name in unit.names {
                assert!(!UNITS[index + 1..].iter().any(|u| u.names.contains(name)), "{name}");
            }
            if let Some(pair) = unit.pair {
                assert_eq!(by_name(pair).unwrap().of, unit.of, "{pair}");
            }
        }
    }
}
