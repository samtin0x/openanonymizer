// SPDX-License-Identifier: BUSL-1.1
//! `cn.ric`: the Chinese Resident Identity Card number (公民身份号码).
//!
//! Source: the national standard GB 11643-1999, as described in
//! <https://zh.wikipedia.org/wiki/中华人民共和国公民身份号码>: 18 characters, a six-digit address code of GB/T 2260,
//! the birth date as YYYYMMDD, a three-digit sequence code and an ISO 7064 MOD 11-2 check character (0-9, X for
//! 10). The address code must be one GB/T 2260 lists for the birth year (`tables::CN_LOC`).
//!
//! Input handling (from the fixture records): full-width forms are read as their ASCII characters, white space
//! around the number is ignored, separators inside it are not accepted, and the check character may be a
//! lower-case x.

use crate::prelude::*;
use crate::tables::CN_LOC;

fn check_char(body: &[char]) -> Result<char> {
    // ISO 7064 MOD 11-2: the weight of each position is 2^(n-1) mod 11, n counted from the right with the check
    // character at n = 1.
    let mut sum = 0;
    let mut weight = 2;
    for &c in body.iter().rev() {
        sum += weight * digit_value(c)?;
        weight = weight * 2 % 11;
    }
    Ok(alphabet_char("0123456789X", (12 - sum % 11) % 11))
}

fn region_known(code: i64, year: i64) -> bool {
    let Ok(code) = u32::try_from(code) else { return false };
    CN_LOC.iter().find(|row| row.0 == code).is_some_and(|row| {
        row.1.iter().any(|&(kind, lo, hi)| kind == 0 || (i64::from(lo) <= year && year <= i64::from(hi)))
    })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, "")));
    ensure(number.len() == 18)?;
    let body = number.head(17);
    ensure(is_digits(body))?;
    let year = body.span(6, 10).parse_i64()?;
    calendar_date(year, body.span(10, 12).parse_i64()?, body.span(12, 14).parse_i64()?)?;
    ensure_component(region_known(body.head(6).parse_i64()?, year))?;
    ensure(check_char(body)? == number.last_char()?)
}
