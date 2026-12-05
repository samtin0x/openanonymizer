// SPDX-License-Identifier: BUSL-1.1
//! `is.kennitala`: the Icelandic identity number of people and organisations (kennitala), a date, two digits, a
//! check digit and a century digit.
//
// Specification: Registers Iceland's kennitala is DDMMYY (organisations add 40 to the day), two further digits, a
// check digit and the century (9 for 1900-1999, 0 for 2000-2099, 8 for 1800-1899). The check digit is 11 minus the
// sum of the first eight digits weighted 3, 2, 7, 6, 5, 4, 3, 2, modulo 11 (0 when the sum is a multiple of 11; a
// result of 10 is never issued).
// Source: https://en.wikipedia.org/wiki/Kennitala (and https://www.skra.is/)

use crate::prelude::*;

const WEIGHTS: [i64; 8] = [3, 2, 7, 6, 5, 4, 3, 2];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: the hyphen is the one separator. The tens of the day and of
    // the month and the century digit are read as ASCII (or full-width) characters, while the other digits may be
    // decimal digits of any script.
    let number = trim(&clean(v, "-"));
    ensure(number.len() == 10)?;
    ensure([0, 2, 9].iter().all(|&i| number[i].is_ascii_digit()))?;
    let digits =
        number.iter().map(|&c| decimal_value(c).map(i64::from).ok_or(Invalid::Number)).collect::<Result<Vec<_>>>()?;
    let check = (11 - weighted_sum(&WEIGHTS, &number)? % 11) % 11;
    ensure(check != 10 && check == digits[8])?;
    let century = match number[9] {
        '8' => 1800,
        '9' => 1900,
        '0' => 2000,
        _ => return Err(Invalid::Component),
    };
    let day = digits[0] * 10 + digits[1];
    let day = if day > 40 { day - 40 } else { day };
    ensure_component(is_calendar_date(century + digits[4] * 10 + digits[5], digits[2] * 10 + digits[3], day))
}
