//! Timers that are typed into Start: `timer 10`, `timer 1h 30m`, `5 min timer`.

const LONGEST: u64 = 24 * 3600;
/// For somebody who only writes "timer".
const USUAL: u32 = 5 * 60;

/// In seconds. `None` if this isn't about a timer.
pub fn read(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let rest = text.strip_prefix("timer").or_else(|| text.strip_suffix("timer"))?;
    // "timers" and "egg-timer" are names of something else.
    let apart = rest.is_empty() || rest.starts_with(' ') || rest.ends_with(' ');
    let rest = rest.trim();
    let rest = rest.strip_prefix("for ").unwrap_or(rest).trim();
    if rest.is_empty() && apart {
        return Some(USUAL);
    }
    let seconds = clock(rest).or_else(|| words(rest)).filter(|_| apart)?;
    (1..=LONGEST).contains(&seconds).then_some(seconds as u32)
}

/// `1:30` is a minute and a half, `1:00:00` an hour.
fn clock(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split(':').collect();
    let good = |p: &&str| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    if !(2..=3).contains(&parts.len()) || !parts.iter().all(good) {
        return None;
    }
    parts.iter().try_fold(0, |sum, part| Some(sum * 60 + part.parse::<u64>().ok()?))
}

/// `10`, `90 s`, `1.5 hours`, `1h30`.
fn words(text: &str) -> Option<u64> {
    let mut rest = text;
    let mut sum = 0.0;
    // A bare number counts minutes, and after minutes it counts seconds.
    let mut next = 60.0;
    while !rest.is_empty() {
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let number: f64 = rest[..end].parse().ok()?;
        rest = rest[end..].trim_start();
        let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
        let size = match &rest[..end] {
            "" => next,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            _ => return None,
        };
        rest = rest[end..].trim_start();
        rest = rest.strip_prefix("and ").unwrap_or(rest).trim_start();
        sum += number * size;
        next = if size > 60.0 { 60.0 } else { 1.0 };
    }
    Some(sum.round() as u64)
}

/// `1 hour 30 minutes`.
pub fn spoken(seconds: u32) -> String {
    let parts = [(seconds / 3600, "hour"), (seconds / 60 % 60, "minute"), (seconds % 60, "second")];
    let part = |(number, word): (u32, &str)| {
        format!("{number} {word}{}", if number == 1 { "" } else { "s" })
    };
    parts.into_iter().filter(|(number, _)| *number > 0).map(part).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_the_ways_to_write_a_timer() {
        for (text, seconds) in [
            ("timer", 300),
            ("timer 10", 600),
            ("Timer 10 min", 600),
            ("timer for 10 minutes", 600),
            ("10 min timer", 600),
            ("timer 90s", 90),
            ("timer 1:30", 90),
            ("timer 1:00:00", 3600),
            ("timer 1h30", 5400),
            ("timer 1h 30m", 5400),
            ("timer 1 hour and 5 minutes", 3900),
            ("timer 1.5 hours", 5400),
            ("timer 2m30", 150),
        ] {
            assert_eq!(read(text), Some(seconds), "{text}");
        }
    }

    #[test]
    fn everything_else_is_a_search() {
        for text in [
            "",
            "time",
            "timers",
            "egg timer",
            "timer app",
            "timer 0",
            "timer 25h",
            "timer 1:",
            "timer 1.2.3",
            "10",
            "timer -5",
            "timer10x",
            "timer 1:2:3:4",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn times_are_easy_to_read() {
        assert_eq!(spoken(600), "10 minutes");
        assert_eq!(spoken(90), "1 minute 30 seconds");
        assert_eq!(spoken(3600), "1 hour");
    }
}
