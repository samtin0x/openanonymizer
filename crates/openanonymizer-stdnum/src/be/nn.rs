// SPDX-License-Identifier: BUSL-1.1
//! `be.nn`: the Belgian national register number (Rijksregisternummer / numéro de registre national).
//!
//! Source: <https://nl.wikipedia.org/wiki/Rijksregisternummer> (Rijksregister, FOD Binnenlandse Zaken): eleven
//! digits, the birth date as YYMMDD (month and/or day 0 when it is not known), a three-digit serial (odd for men,
//! even for women) and two check digits: 97 minus the first nine digits modulo 97; for people born from 2000 on, a
//! 2 is put in front of those nine digits first.
//!
//! Input handling (from the fixture records): spaces, hyphens and dots are separators, white space around the
//! number is ignored and full-width digits are read as digits. A 20xx birth year is tried only when it is not
//! after `today`'s year. The birth date is read from digits of any script, even where `validate` refuses them.

use crate::prelude::*;
use crate::Date;

pub(crate) fn compact(v: &[char]) -> Vec<char> {
    trim(&clean(v, " -."))
}

/// The birth year, month and day of a compact eleven-digit number, or None for a month or day written as 00.
/// The century follows from which check digits match; a BIS month (plus 20 or plus 40) is brought back to 0-12.
/// Digits of any script are read here (as the fixture's birth dates show); [`validate`] wants ASCII digits.
pub(crate) fn birth_date_parts(number: &[char], today: Date) -> Result<(Option<i64>, Option<i64>, Option<i64>)> {
    ensure(number.len() == 11 && number.iter().all(|&c| is_decimal(c)))?;
    let body = number.head(9).parse_i64()?;
    let check = number.tail(2).parse_i64()?;
    let yy = number.head(2).parse_i64()?;
    let year = if 97 - body % 97 == check {
        1900 + yy
    } else if 2000 + yy <= i64::from(today.0) && 97 - (2_000_000_000 + body) % 97 == check {
        2000 + yy
    } else {
        return Err(Invalid::Number);
    };
    let month = match number.span(2, 4).parse_i64()? {
        m if m >= 40 => m - 40,
        m if m >= 20 => m - 20,
        m => m,
    };
    let day = number.span(4, 6).parse_i64()?;
    let known = |x: i64| (x != 0).then_some(x);
    Ok((Some(year), known(month), known(day)))
}

/// The parts of a birth date that are given must form a date.
pub(crate) fn check_date((year, month, day): (Option<i64>, Option<i64>, Option<i64>)) -> Result<()> {
    match (year, month, day) {
        (Some(y), Some(m), Some(d)) => calendar_date(y, m, d).map(|_| ()),
        (_, Some(m), None) => ensure_component((1..=12).contains(&m)),
        (_, None, Some(d)) => ensure_component((1..=31).contains(&d)),
        _ => Ok(()),
    }
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = compact(v);
    ensure(is_digits(&number))?;
    let parts = birth_date_parts(&number, today)?;
    ensure_component(number.span(2, 4).parse_i64()? <= 12)?;
    check_date(parts)
}

pub(crate) fn birth_date(v: &[char], today: Date) -> Result<Option<Date>> {
    match birth_date_parts(&compact(v), today)? {
        (Some(y), Some(m), Some(d)) => calendar_date(y, m, d).map(Some),
        _ => Ok(None),
    }
}
