// SPDX-License-Identifier: BUSL-1.1
//! `no.fodselsnummer`: the Norwegian national identity number (fødselsnummer), DDMMYY, three individual digits
//! and two check digits.
//
// Sources: Skatteetaten, "Fødselsnummer",
// https://www.skatteetaten.no/person/folkeregister/identitetsnummer/fodselsnummer/ and
// https://no.wikipedia.org/wiki/Fødselsnummer : check digits K1 (weights 3,7,6,1,8,9,4,5,2) and K2 (weights
// 5,4,3,2,7,6,5,4,3,2), each 11 minus the sum modulo 11, 0 for 11, never 10; the individual number gives the
// century (000-499: 1900-1999, 500-749 with year 54-99: 1854-1899, 500-999 with year 00-39: 2000-2039, 900-999
// with year 40-99: 1940-1999); a D-number adds 4 to the first day digit and an H-number to the first month digit.
// Input handling (from the recorded verdicts): spaces, hyphens and colons are separators (other white space,
// such as a line break, is not removed), and a birth date after `today` is invalid.

use crate::prelude::*;
use crate::Date;

const K1: [i64; 9] = [3, 7, 6, 1, 8, 9, 4, 5, 2];
const K2: [i64; 10] = [5, 4, 3, 2, 7, 6, 5, 4, 3, 2];

/// 11 minus `sum` modulo 11, with 11 written 0; `None` for 10, which is not a digit.
fn mod11_check(sum: i64) -> Option<i64> {
    match 11 - sum % 11 {
        11 => Some(0),
        10 => None,
        c => Some(c),
    }
}

/// The birth year, from the two year digits and the three-digit individual number.
fn birth_year(yy: i64, individual: i64) -> Result<i64> {
    match individual {
        500..=749 if yy >= 54 => Ok(1800 + yy),
        500..=999 if yy < 40 => Ok(2000 + yy),
        0..=499 | 900..=999 => Ok(1900 + yy),
        _ => Err(Invalid::Component),
    }
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = clean(v, " :-");
    ensure(number.len() == 11 && is_digits(&number))?;
    let k1 = mod11_check(weighted_sum(&K1, &number)?).ok_or(Invalid::Number)?;
    ensure(is_digit_of(number.char_at(9)?, k1))?;
    let k2 = mod11_check(weighted_sum(&K2, &number)?).ok_or(Invalid::Number)?;
    ensure(is_digit_of(number.char_at(10)?, k2))?;
    let mut day = number.head(2).parse_i64()?;
    let mut month = number.span(2, 4).parse_i64()?;
    if day > 40 {
        day -= 40;
    }
    if month > 40 {
        month -= 40;
    }
    let year = birth_year(number.span(4, 6).parse_i64()?, number.span(6, 9).parse_i64()?)?;
    let born = calendar_date(year, month, day)?;
    ensure_component(born <= today)
}
