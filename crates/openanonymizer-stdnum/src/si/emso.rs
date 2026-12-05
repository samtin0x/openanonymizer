// SPDX-License-Identifier: BUSL-1.1
//! `si.emso`: the Slovenian unique master citizen number (EMŠO), 13 digits: birth date `DDMMYYY`, register area,
//! serial number and a check digit.
//!
//! Source: Zakon o centralnem registru prebivalstva (ZCRP, Uradni list RS 72/06) and its rules on the composition of
//! EMŠO, as summarised in "Unique Master Citizen Number",
//! <https://en.wikipedia.org/wiki/Unique_Master_Citizen_Number>: the year is written with its last three digits;
//! the check digit is 11 minus the sum of the first twelve digits weighted 7, 6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2
//! modulo 11, written 0 when that is 10 or 11.
//!
//! Input handling (from the recorded verdicts): spaces are separators and white space around the number is ignored;
//! a three-digit year from 800 on is in the 1000s (1800-1999), below 800 in the 2000s; the birth date is read from
//! the first seven characters whatever the length.

use crate::prelude::*;
use crate::Date;

const WEIGHTS: [i64; 12] = [7, 6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2];

fn compact(v: &[char]) -> Vec<char> {
    trim(&clean(v, " "))
}

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = compact(v);
    let day = number.span(0, 2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let mut year = number.span(4, 7).parse_i64()?;
    year += if year < 800 { 2000 } else { 1000 };
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    ensure(is_digits(&number) && number.len() == 13)?;
    birth_date(&number)?;
    let check = 11 - weighted_sum(&WEIGHTS, &number)? % 11;
    ensure(is_digit_of(number[12], if check >= 10 { 0 } else { check }))
}
