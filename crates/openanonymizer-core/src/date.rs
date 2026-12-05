//! The calendar date the date-dependent checks treat as "today".
use crate::error::Error;
use std::fmt;
use std::str::FromStr;

/// A valid date of the proleptic Gregorian calendar, year 1 to 9999.
///
/// The date-dependent checks (recent birth dates, date stamps, the birth date inside some national IDs) compare
/// against it, so it is checked once here instead of trusted everywhere.
///
/// ```
/// use openanonymizer_core::Date;
///
/// let d = Date::new(2024, 2, 29)?;
/// assert_eq!((d.year(), d.month(), d.day()), (2024, 2, 29));
/// assert_eq!(d.to_string(), "2024-02-29");
/// assert_eq!("2024-02-29".parse::<Date>()?, d);
/// assert!(Date::new(2023, 2, 29).is_err(), "not a leap year");
/// # Ok::<(), openanonymizer_core::Error>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// The date `year`-`month`-`day`.
    ///
    /// # Errors
    /// [`Error::InvalidDate`] when the year is outside 1..=9999, the month outside 1..=12 or the day outside that
    /// month.
    ///
    /// # Panics
    /// Never: a checked month and day fit a byte.
    pub fn new(year: i32, month: u32, day: u32) -> Result<Date, Error> {
        let invalid = || Error::InvalidDate { value: format!("{year}-{month}-{day}") };
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err(invalid());
        }
        if day == 0 || day > days_in_month(year, month) {
            return Err(invalid());
        }
        let field = |x: u32| u8::try_from(x).expect("a month or day of a checked date fits a byte");
        Ok(Date { year, month: field(month), day: field(day) })
    }

    /// The year (1 to 9999).
    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    /// The month (1 to 12).
    #[must_use]
    pub const fn month(self) -> u32 {
        self.month as u32
    }

    /// The day of the month (1 to 31).
    #[must_use]
    pub const fn day(self) -> u32 {
        self.day as u32
    }

    /// Today's date in UTC, from the system clock.
    ///
    /// Not available on `wasm32-unknown-unknown`, which has no clock: pass the date in from the host there.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn today_utc() -> Date {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let (y, m, d) = civil_from_days(i64::try_from(secs / 86_400).unwrap_or(i64::MAX));
        // a system clock before year 1 or after 9999 is not a date this engine can reason about
        Date::new(y, m, d).unwrap_or(Date { year: 9999, month: 12, day: 31 })
    }

    /// The (year, month, day) triple the detectors work with.
    pub(crate) const fn ymd(self) -> openanonymizer_stdnum::Date {
        (self.year, self.month as u32, self.day as u32)
    }
}

impl TryFrom<(i32, u32, u32)> for Date {
    type Error = Error;

    fn try_from((year, month, day): (i32, u32, u32)) -> Result<Date, Error> {
        Date::new(year, month, day)
    }
}

impl From<Date> for (i32, u32, u32) {
    fn from(d: Date) -> (i32, u32, u32) {
        d.ymd()
    }
}

/// ISO 8601: `YYYY-MM-DD`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Parses ISO 8601 `YYYY-MM-DD` (four-digit year, two-digit month and day).
impl FromStr for Date {
    type Err = Error;

    fn from_str(s: &str) -> Result<Date, Error> {
        let b = s.as_bytes();
        let shape = b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !shape {
            return Err(Error::InvalidDate { value: s.to_owned() });
        }
        let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
        let year = s[0..4].parse::<i32>().unwrap_or(0);
        Date::new(year, num(5..7), num(8..10))
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The civil date `z` days after the Unix epoch (Howard Hinnant's algorithm), as (year, month, day).
///
/// # Panics
/// If the year falls outside `i32`, which needs a day count beyond 780 billion.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let year = i32::try_from(year).expect("the year of an i64 day count from a date fits i32");
    let field = |x: i64| u32::try_from(x).expect("the algorithm yields a month in 1..=12 and a day in 1..=31");
    (year, field(m), field(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_matches_the_proleptic_gregorian_calendar() {
        // days since the Unix epoch, checked against an independent calendar implementation
        for (days, date) in [
            (0, (1970, 1, 1)),
            (-1, (1969, 12, 31)),
            (11_016, (2000, 2, 29)),
            (19_723, (2024, 1, 1)),
            (20_468, (2026, 1, 15)),
        ] {
            assert_eq!(civil_from_days(days), date, "day {days}");
        }
    }

    #[test]
    fn new_accepts_exactly_the_calendar_dates() {
        for (y, m, d) in [(1, 1, 1), (9999, 12, 31), (2000, 2, 29), (2024, 2, 29), (2026, 4, 30), (2026, 1, 31)] {
            let date = Date::new(y, m, d).unwrap_or_else(|e| panic!("{y}-{m}-{d}: {e}"));
            assert_eq!(date.ymd(), (y, m, d));
        }
        for (y, m, d) in [
            (0, 1, 1),
            (10_000, 1, 1),
            (-5, 6, 1),
            (2026, 0, 1),
            (2026, 13, 1),
            (2026, 1, 0),
            (2026, 1, 32),
            (2026, 4, 31),
            (1900, 2, 29),
            (2023, 2, 29),
            (2026, u32::MAX, 1),
        ] {
            assert_eq!(Date::new(y, m, d), Err(Error::InvalidDate { value: format!("{y}-{m}-{d}") }));
        }
    }

    #[test]
    fn iso_text_round_trips() {
        let d = Date::new(987, 3, 4).unwrap();
        assert_eq!(d.to_string(), "0987-03-04");
        assert_eq!("0987-03-04".parse::<Date>(), Ok(d));
        for bad in ["", "2026-1-15", "2026/01/15", "2026-01-15T00:00", "+026-01-15", "2026-02-30", "２026-01-15"] {
            assert!(bad.parse::<Date>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn dates_order_chronologically() {
        let d = |y, m, dd| Date::new(y, m, dd).unwrap();
        assert!(d(2025, 12, 31) < d(2026, 1, 1));
        assert!(d(2026, 1, 31) < d(2026, 2, 1));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn today_utc_is_after_this_code_was_written() {
        assert!(Date::today_utc() >= Date::new(2026, 1, 1).unwrap());
    }
}
