// SPDX-License-Identifier: BUSL-1.1
//! `in.gstin`: the Indian GST identification number, a state code, the holder's PAN, an entity code, `Z` and a
//! check character.
//
// Specification: the GSTIN is 15 characters: the 2-digit GST state code, the 10-character PAN, an entity number
// (1-9, then A-Z) for the registrations under one PAN in a state, the letter Z by default, and a check character
// computed with the Luhn mod N algorithm over the alphabet 0-9A-Z.
// Source: https://learn.microsoft.com/en-us/purview/sit-defn-india-gst-number (and
// https://en.wikipedia.org/wiki/Luhn_mod_N_algorithm)

use super::pan::is_pan;
use crate::checksum::luhn;
use crate::prelude::*;

const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The GST state codes: 01 to 38, 97 (other territory) and 99 (centre jurisdiction).
fn is_state_code(code: &[char]) -> bool {
    code.len() == 2
        && code.iter().all(char::is_ascii_digit)
        && code.parse_i64().is_ok_and(|n| (1..=38).contains(&n) || n == 97 || n == 99)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators, letters may be lower
    // case, digits are ASCII (or full-width).
    let number = to_upper(&trim(&clean(v, " -")));
    ensure(number.len() == 15)?;
    ensure(is_state_code(number.head(2)) && is_pan(number.span(2, 12)))?;
    ensure(matches!(number[12], '1'..='9' | 'A'..='Z') && number[13] == 'Z')?;
    luhn::validate_in(&number, ALPHABET).map(|_| ())
}
