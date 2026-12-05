// SPDX-License-Identifier: BUSL-1.1
//! `ee.ik`: the Estonian personal identification code (isikukood), 11 digits `GYYMMDDSSSC`.
//!
//! Source: standard EVS 585:2007 "Isikukood. Struktuur", as described at <https://et.wikipedia.org/wiki/Isikukood>:
//! `G` gives sex and century (1-2: 1800s, 3-4: 1900s, 5-6: 2000s, 7-8: 2100s), then the birth date `YYMMDD`, a
//! serial number and a modulo-11 check digit: weights 1..9,1, and when the remainder is 10 a second pass with
//! weights 3..9,1,2,3; a second remainder of 10 gives 0.

use crate::prelude::*;
use crate::Date;

/// The birth date in the code (spaces and surrounding white space ignored). Only the first seven characters are
/// read: an ASCII century digit, then each date field as an integer (digits of any script), as the fixture records.
pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = trim(&clean(v, " "));
    let century = match number.first() {
        Some('1' | '2') => 1800,
        Some('3' | '4') => 1900,
        Some('5' | '6') => 2000,
        Some('7' | '8') => 2100,
        _ => return Err(Invalid::Component),
    };
    let year = century + number.span(1, 3).parse_i64()?;
    let month = number.span(3, 5).parse_i64()?;
    let day = number.span(5, 7).parse_i64()?;
    calendar_date(year, month, day)
}

/// The check digit of the first ten digits.
pub(crate) fn calc_check_digit(number: &[char]) -> Result<i64> {
    let body = number.head(10);
    let first = weighted_sum(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 1], body)? % 11;
    if first < 10 {
        return Ok(first);
    }
    let second = weighted_sum(&[3, 4, 5, 6, 7, 8, 9, 1, 2, 3], body)? % 11;
    Ok(if second < 10 { second } else { 0 })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Spaces are dropped, as is surrounding white space (fixture).
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    birth_date(&number)?;
    ensure(is_digit_of(number[10], calc_check_digit(&number)?))
}
