//! Generalisation instead of a fake value: a date of birth becomes its year, an age its ten-year band, and anyone
//! 90 or older becomes "90+" (HIPAA Safe Harbor aggregates ages over 89). Many values share one generalised value,
//! so these cannot be mapped back.
use super::stream::Stream;
use super::Gen;
use crate::detectors::birth_date::date_of;
use crate::text::chars::parse_decimal;
use openanonymizer_stdnum::Date;

/// The value that stands for every age of 90 and over.
pub(crate) const TOP_CODED: &str = "90+";

/// The age at which values are top-coded.
const TOP_AGE: i64 = 90;

/// The first run of decimal digits of `s` (any script), as a number.
fn first_number(s: &str) -> Option<i64> {
    let is_digit = |c: char| parse_decimal(c.encode_utf8(&mut [0; 4])).is_some();
    let start = s.find(is_digit)?;
    let end = s[start..].find(|c: char| !is_digit(c)).map_or(s.len(), |n| start + n);
    parse_decimal(&s[start..end])
}

/// The birth date of `value`: a date it reads as, else a four-digit year in it from 1880 to `today` (as January 1).
fn birth_date(value: &str, today: Date) -> Option<Date> {
    if let Some(d) = date_of(value, today) {
        return Some(d);
    }
    value
        .split(|c: char| !c.is_ascii_digit())
        .filter(|run| run.len() == 4)
        .filter_map(|run| run.parse::<i32>().ok())
        .find(|y| (1880..=today.0).contains(y))
        .map(|y| (y, 1, 1))
}

/// `DATE_OF_BIRTH`: the year of birth, or "90+" when the year alone allows an age of 90 or more (so the year
/// never tells that someone is over 89).
pub(crate) fn birth_year(g: &Gen<'_>, value: &str, _: &mut Stream<'_>) -> Option<String> {
    let born = birth_date(value, g.today)?;
    let oldest = i64::from(g.today.0) - i64::from(born.0);
    Some(if oldest >= TOP_AGE { TOP_CODED.to_owned() } else { born.0.to_string() })
}

/// `QUASI_AGE`: the ten-year band of the age ("40-49"), or "90+".
pub(crate) fn age_band(_: &Gen<'_>, value: &str, _: &mut Stream<'_>) -> Option<String> {
    let n = first_number(value)?;
    if n >= TOP_AGE {
        return Some(TOP_CODED.to_owned());
    }
    let low = n / 10 * 10;
    Some(format!("{low}-{}", low + 9))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_birth_dates() {
        assert_eq!(first_number("46 years"), Some(46));
        assert_eq!(first_number("\u{664}\u{666}"), Some(46));
        assert_eq!(birth_date("14 March 1982", (2026, 12, 1)), Some((1982, 3, 14)));
        assert_eq!(birth_date("born in 1931", (2026, 12, 1)), Some((1931, 1, 1)));
        assert_eq!(birth_date("n/a", (2026, 12, 1)), None);
    }
}
