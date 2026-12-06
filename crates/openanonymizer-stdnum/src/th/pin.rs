// SPDX-License-Identifier: BUSL-1.1
//! `th.pin`: the Thai personal identification number (เลขประจำตัวประชาชน), 13 digits ending in a check digit.
//!
//! Source: the Department of Provincial Administration's 13-digit scheme as described in
//! <https://en.wikipedia.org/wiki/Thai_identity_card> (first digit: person category 1 to 8; digit 13: checksum).
//! The checksum: the first 12 digits weighted 13 down to 2, summed; the check digit is 11 minus the sum modulo 11,
//! keeping its units digit (so 10 gives 0 and 11 gives 1).
//! Input handling inferred from the recorded verdicts: spaces and hyphens (and their Unicode variants) are
//! separators, surrounding white space is ignored, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

/// The check digit of the first 12 digits of `number`.
pub(crate) fn check_digit(number: &[char]) -> Result<i64> {
    let weights: Vec<i64> = (2..=13).rev().collect();
    let sum = weighted_sum(&weights, number.head(12))?;
    Ok((11 - sum % 11) % 10)
}

/// The number without separators, when it is 13 ASCII digits with a correct check digit.
pub(crate) fn checked_digits(v: &[char]) -> Result<Vec<char>> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 13 && number.iter().all(char::is_ascii_digit))?;
    ensure(is_digit_of(number[12], check_digit(&number)?))?;
    Ok(number)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = checked_digits(v)?;
    // Categories 1 to 8 are assigned to people; 0 is reserved for other registers (juristic persons) and 9 unused.
    ensure_component(('1'..='8').contains(&number[0]))
}
