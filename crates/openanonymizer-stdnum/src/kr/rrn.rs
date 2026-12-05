// SPDX-License-Identifier: BUSL-1.1
//! `kr.rrn`: the South Korean resident registration number (주민등록번호), YYMMDD-SXXXXXC in 13 digits.
//
// Source: https://en.wikipedia.org/wiki/Resident_registration_number (Ministry of the Interior and Safety
// scheme): six digits of birth date; a seventh digit giving sex and century (9/0: 1800s; 1/2 and the foreigners'
// 5/6: 1900s; 3/4 and 7/8: 2000s); and a check digit (11 - sum mod 11) mod 10 over the weights
// 2,3,4,5,6,7,8,9,2,3,4,5.
// Input handling (from the recorded verdicts): hyphens are separators (spaces inside the number are not) and
// surrounding white space is ignored.

use crate::prelude::*;

const WEIGHTS: [i64; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "-"));
    ensure(number.len() == 13 && is_digits(&number))?;
    let century = match digit_value(number.char_at(6)?)? {
        9 | 0 => 1800,
        1 | 2 | 5 | 6 => 1900,
        _ => 2000,
    };
    let year = century + number.head(2).parse_i64()?;
    calendar_date(year, number.span(2, 4).parse_i64()?, number.span(4, 6).parse_i64()?)?;
    let check = (11 - weighted_sum(&WEIGHTS, &number)? % 11) % 10;
    ensure(is_digit_of(number.char_at(12)?, check))
}
