//! Dates inside identifiers: the date fields of a layout, and the clock that tells a recent date stamp (a
//! timestamp or a reference) from a birth date.

use crate::matching::Rx;
use crate::rule;
use crate::text::chars::parse_decimal;
use crate::text::Text;
use openanonymizer_stdnum::{Date, Scheme};
use std::ops::Range;
use std::sync::LazyLock;

static DATE8_REF: LazyLock<Rx> = rule!("registry.date8_ref");

/// The decimal number in characters `range` of `s` (any script's digits), or None.
pub(crate) fn number_at(s: &str, range: Range<usize>) -> Option<i64> {
    let digits: String = s.chars().skip(range.start).take(range.len()).collect();
    parse_decimal(&digits)
}

/// What [`field`] reads for characters that are not a decimal number: below every hour, minute, day and month
/// range, and a fixed input to the two-digit-year test.
const NOT_A_NUMBER: i64 = -999;

/// The decimal number in characters `range` of `s`, or [`NOT_A_NUMBER`].
fn field(s: &str, range: Range<usize>) -> i64 {
    number_at(s, range).unwrap_or(NOT_A_NUMBER)
}

/// A day that exists in a month, February 29 included in every year (a layout's date field has no year to check
/// it against, or a two-digit one). False when either is missing.
pub(crate) fn is_day_of_month(day: Option<i64>, month: Option<i64>) -> bool {
    const LAST_DAY: [i64; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (Some(day), Some(month)) = (day, month) else { return false };
    usize::try_from(month - 1).ok().and_then(|i| LAST_DAY.get(i)).is_some_and(|&last| 1 <= day && day <= last)
}

/// `YYMMDD`: a day and month at characters 4..6 and 2..4.
pub(crate) fn ymd6(s: &str) -> bool {
    is_day_of_month(number_at(s, 4..6), number_at(s, 2..4))
}

/// `DDMMYY`: a day and month at characters 0..2 and 2..4.
pub(crate) fn dmy6(s: &str) -> bool {
    is_day_of_month(number_at(s, 0..2), number_at(s, 2..4))
}

/// `YYYYMMDD` in the 1900s or 2000s.
pub(crate) fn ymd8(s: &str) -> bool {
    let century: String = s.chars().take(2).collect();
    (century == "19" || century == "20") && is_day_of_month(number_at(s, 6..8), number_at(s, 4..6))
}

/// The Czech and Slovak `YYMMDD`, whose month carries 20, 50 or 70 for women and for later series.
pub(crate) fn cz_date(s: &str) -> bool {
    let Some(month) = number_at(s, 2..4) else { return false };
    for offset in [0, 20, 50, 70] {
        if (1..=12).contains(&(month - offset)) {
            return is_day_of_month(number_at(s, 4..6), Some(month - offset));
        }
    }
    false
}

/// The Norwegian `DDMMYY`, whose day carries 40 for a D-number and month 40 or 80 for an H- or FH-number.
pub(crate) fn no_date(s: &str) -> bool {
    let day = number_at(s, 0..2).map(|d| if d > 40 { d - 40 } else { d });
    let month = number_at(s, 2..4).map(|m| match m {
        81.. => m - 80,
        41.. => m - 40,
        _ => m,
    });
    is_day_of_month(day, month)
}

#[must_use]
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn valid_date(y: i64, m: i64, d: i64) -> bool {
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let ml = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    usize::try_from(m - 1).ok().and_then(|i| ml.get(i)).is_some_and(|&last| d <= last)
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub today: Date,
}

impl Clock {
    fn yy_now(&self) -> i64 {
        i64::from(self.today.0).rem_euclid(100)
    }
    #[must_use]
    pub fn hhmm(s: &str) -> bool {
        field(s, 0..2) < 24 && field(s, 2..4) < 60
    }
    #[must_use]
    pub fn recent_yy(&self, yy: i64) -> bool {
        let now = self.yy_now();
        (now - yy).rem_euclid(100) <= 5 || (yy - now).rem_euclid(100) == 1
    }
    /// A full date in the last ~5 years or in the future.
    #[must_use]
    pub fn recent_date(&self, d: Date) -> bool {
        let t = days_from_civil(i64::from(self.today.0), i64::from(self.today.1), i64::from(self.today.2));
        days_from_civil(i64::from(d.0), i64::from(d.1), i64::from(d.2)) > t - 5 * 365
    }
    #[must_use]
    pub fn nordic_stamp(&self, v: &str) -> bool {
        let n = v.chars().count();
        if n == 12 {
            return v.starts_with("20") && ymd8(&v[..8]) && (Self::hhmm(&v[8..]) || self.recent_yy(field(v, 2..4)));
        }
        n == 10
            && (ymd6(v) && self.recent_yy(field(v, 0..2))
                || dmy6(v) && self.recent_yy(field(v, 4..6)) && (Self::hhmm(&v[6..]) || !ymd6(v)))
    }
    #[must_use]
    pub fn cz_stamp(&self, v: &str) -> bool {
        let m = field(v, 2..4);
        v.starts_with("20") && (1..=12).contains(&field(v, 4..6))
            || (21..=32).contains(&m)
            || (71..=82).contains(&m)
            || cz_date(v) && self.recent_yy(field(v, 0..2))
    }
    /// A yyyymmdd date used as a reference.
    pub fn date_stamp(&self, seg: &str) -> bool {
        let t = Text::new(seg);
        let Some(m) = DATE8_REF.find_exact(&t, 0, t.len()) else { return false };
        if !ymd8(&seg.chars().take(8).collect::<String>()) {
            return false;
        }
        if m.group(1).is_none() {
            return true;
        }
        let (y, mo, d) = (field(seg, 0..4), field(seg, 4..6), field(seg, 6..8));
        if !valid_date(y, mo, d) {
            return false; // February 29 of a common year: not a date at all
        }
        let (Ok(y), Ok(mo), Ok(d)) = (i32::try_from(y), u32::try_from(mo), u32::try_from(d)) else { return false };
        self.recent_date((y, mo, d))
    }
    #[must_use]
    pub fn kr_stamp(&self, v: &str) -> bool {
        ymd6(v) && self.recent_yy(field(v, 0..2))
    }
    #[must_use]
    pub fn hu_stamp(&self, v: &str) -> bool {
        self.recent_yy(field(v, 1..3))
    }
    #[must_use]
    pub fn birth(&self, scheme: Scheme, v: &str, ean: bool) -> bool {
        if ean && v.chars().count() == 13 && Scheme::Ean.is_valid(v) {
            return true;
        }
        match scheme.birth_date_on(v, self.today) {
            Some(d) => self.recent_date(d),
            None => true,
        }
    }
    #[must_use]
    pub fn lv_stamp(&self, v: &str) -> bool {
        !v.starts_with("32") && dmy6(v) && self.recent_yy(field(v, 4..6))
    }
}

#[must_use]
pub fn epoch_ms(v: &str) -> bool {
    v.chars().count() == 13 && {
        let h: String = v.chars().take(2).collect();
        h.as_str() >= "14" && h.as_str() <= "19"
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stamp {
    None,
    Kr,
    Nordic,
    Cz,
    Hu,
    Lv,
    Pesel,
    BirthEe,
    BirthBe,
    BirthRo,
    BirthSi,
}

impl Clock {
    #[must_use]
    pub fn stamp(&self, s: Stamp, v: &str) -> bool {
        match s {
            Stamp::None => false,
            Stamp::Kr => self.kr_stamp(v),
            Stamp::Nordic => self.nordic_stamp(v),
            Stamp::Cz => self.cz_stamp(v),
            Stamp::Hu => self.hu_stamp(v),
            Stamp::Lv => self.lv_stamp(v),
            Stamp::Pesel => self.birth(Scheme::PlPesel, v, false),
            Stamp::BirthEe => self.birth(Scheme::EeIk, v, false),
            Stamp::BirthBe => self.birth(Scheme::BeNn, v, false),
            Stamp::BirthRo => self.birth(Scheme::RoCnp, v, true),
            Stamp::BirthSi => self.birth(Scheme::SiEmso, v, true),
        }
    }
}
