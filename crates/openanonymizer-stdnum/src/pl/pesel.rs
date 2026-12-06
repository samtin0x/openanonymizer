// SPDX-License-Identifier: BUSL-1.1
//! `pl.pesel`: the Polish national identification number (PESEL), 11 digits: birth date, serial, sex and a check
//! digit.
//!
//! Source: Ustawa z dnia 24 września 2010 r. o ewidencji ludności, art. 15, and the Ministry of Digital Affairs'
//! description of the number, <https://www.gov.pl/web/gov/czym-jest-numer-pesel>: the birth date is written
//! `YYMMDD`, with 80 added to the month for 1800-1899, 0 for 1900-1999, 20 for 2000-2099, 40 for 2100-2199 and
//! 60 for 2200-2299; the check digit makes the sum of the digits weighted 1, 3, 7, 9, 1, 3, 7, 9, 1, 3, 1 a
//! multiple of 10.
//!
//! Input handling (from the recorded verdicts): spaces and hyphens are separators and white space around the
//! number is ignored; the birth date is read from the first six characters whatever the length.

use crate::prelude::*;
use crate::Date;

fn compact(v: &[char]) -> Vec<char> {
    trim(&clean(v, " -"))
}

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = compact(v);
    let year = number.span(0, 2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let day = number.span(4, 6).parse_i64()?;
    // The month offset names the century: 0 → 1900s, 20 → 2000s, 40 → 2100s, 60 → 2200s, 80 → 1800s.
    let century = match month.div_euclid(20) {
        0 => 1900,
        1 => 2000,
        2 => 2100,
        3 => 2200,
        4 => 1800,
        _ => return Err(Invalid::Component),
    };
    calendar_date(century + year, month.rem_euclid(20), day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    ensure(is_digits(&number) && number.len() == 11)?;
    birth_date(&number)?;
    ensure(weighted_sum(&[1, 3, 7, 9, 1, 3, 7, 9, 1, 3, 1], &number)? % 10 == 0)
}
