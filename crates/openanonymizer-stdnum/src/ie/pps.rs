// SPDX-License-Identifier: BUSL-1.1
//! `ie.pps`: the Irish Personal Public Service number, seven digits, a check letter and an optional second letter.
//
// Specification: the digits are weighted 8 down to 2 and the second letter 9 (its alphabet position, A = 1; W or
// none = 0); the sum modulo 23 picks the check letter, 0 giving W and n the n-th letter of the alphabet. The second
// letter is A or B for individuals, H for non-individuals, and W for the former married women's numbers.
// Source: https://en.wikipedia.org/wiki/Personal_Public_Service_Number

use crate::prelude::*;

/// The check letters by remainder modulo 23.
const CHECK: &str = "WABCDEFGHIJKLMNOPQRSTUV";

/// The weight-9 value of the second letter (or of its absence).
fn suffix_value(suffix: &[char]) -> Result<i64> {
    match suffix {
        [] | ['W' | 'T' | 'X'] => Ok(0),
        ['A'] => Ok(1),
        ['B'] => Ok(2),
        ['H'] => Ok(8),
        _ => Err(Invalid::Number),
    }
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators, letters may be lower
    // case, the digits may be decimal digits of any script, and the suffixes T and X count as 0 like W.
    let number = to_upper(&trim(&clean(v, " -")));
    ensure(matches!(number.len(), 8 | 9))?;
    let mut sum = 0;
    for (weight, &c) in (2..=8).rev().zip(number.head(7)) {
        sum += weight * decimal_value(c).map(i64::from).ok_or(Invalid::Number)?;
    }
    sum += 9 * suffix_value(number.after(8))?;
    ensure(number[7] == alphabet_char(CHECK, sum % 23))
}
