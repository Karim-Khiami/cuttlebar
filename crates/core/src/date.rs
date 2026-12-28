//! Days, weeks and months.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    /// From 1.
    pub month: u8,
    pub day: u8,
}

impl Default for Date {
    fn default() -> Self {
        Self { year: 1970, month: 1, day: 1 }
    }
}

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const DAYS: [&str; 7] =
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
/// From Monday, like the numbers that Windows uses.
pub const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

impl Date {
    pub const fn new(year: i32, month: u8, day: u8) -> Self {
        Self { year, month, day }
    }

    /// Days since 1 January 1970.
    pub fn number(self) -> i64 {
        // A year that starts in March has its leap day at the end, so the
        // length of the months before it never changes.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let month = (i64::from(self.month) + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
        year * 365 + leap_days + day_of_year - 719_468
    }

    /// 0 is Monday.
    pub fn weekday(self) -> u8 {
        // 1 January 1970 was a Thursday.
        (self.number() + 3).rem_euclid(7) as u8
    }

    /// The first day of the month that comes this many months later.
    pub fn month_after(self, months: i32) -> Self {
        let all = self.year * 12 + i32::from(self.month) - 1 + months;
        Self::new(all.div_euclid(12), all.rem_euclid(12) as u8 + 1, 1)
    }

    pub fn days_in_month(self) -> u8 {
        (self.month_after(1).number() - self.month_after(0).number()) as u8
    }

    fn next(self) -> Self {
        if self.day < self.days_in_month() {
            Self { day: self.day + 1, ..self }
        } else {
            self.month_after(1)
        }
    }

    /// Six weeks that contain the whole month of this date.
    pub fn weeks(self, first_weekday: u8) -> [Self; 42] {
        let first = self.month_after(0);
        let before = (first.weekday() + 7 - first_weekday) % 7;
        let mut day = first;
        if before > 0 {
            let last = first.month_after(-1);
            day = Self { day: last.days_in_month() - before + 1, ..last };
        }
        std::array::from_fn(|_| {
            let this = day;
            day = day.next();
            this
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_days() {
        assert_eq!(Date::new(1970, 1, 1).number(), 0);
        assert_eq!(Date::new(2000, 3, 1).number(), 11_017);
        // 26 December 2026 is a Saturday, 29 February 2024 was a Thursday.
        assert_eq!(Date::new(2026, 12, 26).weekday(), 5);
        assert_eq!(Date::new(2024, 2, 29).weekday(), 3);
    }

    #[test]
    fn months_have_the_right_length() {
        let days = |y, m| Date::new(y, m, 1).days_in_month();
        assert_eq!((days(2024, 2), days(2026, 2), days(2100, 2), days(2000, 2)), (29, 28, 28, 29));
        assert_eq!((days(2026, 12), days(2026, 4)), (31, 30));
        assert_eq!(Date::new(2026, 12, 26).month_after(1), Date::new(2027, 1, 1));
        assert_eq!(Date::new(2026, 1, 31).month_after(-1), Date::new(2025, 12, 1));
    }

    #[test]
    fn six_weeks_follow_each_other_and_contain_the_month() {
        for first_weekday in [0, 5, 6] {
            for month in 1..=12 {
                let weeks = Date::new(2026, month, 1).weeks(first_weekday);
                assert_eq!(weeks[0].weekday(), first_weekday);
                assert!(weeks.windows(2).all(|d| d[1].number() == d[0].number() + 1));
                let own = weeks.iter().filter(|d| d.month == month).count();
                assert_eq!(own, usize::from(Date::new(2026, month, 1).days_in_month()));
            }
        }
    }
}
