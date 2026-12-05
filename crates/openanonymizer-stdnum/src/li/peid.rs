// SPDX-License-Identifier: BUSL-1.1
//! `li.peid`: the Liechtenstein personal identification number (PEID), up to 12 digits without a check digit.
//
// Source: OECD, Liechtenstein TIN sheet,
// https://www.oecd.org/content/dam/oecd/en/topics/policy-issue-focus/aeoi/liechtenstein-tin.pdf : the PEID has
// at most twelve digits, only numerals, and leading zeros may be left out.
// Input handling (from the recorded verdicts): spaces and dots are separators, surrounding white space is
// ignored, and leading zeros are dropped before the length (4 to 12 digits) is checked.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim_start_char(&trim(&clean(v, " .")), '0');
    ensure((4..=12).contains(&number.len()) && is_digits(&number))
}
