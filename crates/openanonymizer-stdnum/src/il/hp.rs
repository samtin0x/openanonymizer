// SPDX-License-Identifier: BUSL-1.1
//! `il.hp`: the Israeli company number (Mispar Hevra, ח.פ.), nine digits starting with 5 and ending in a Luhn check
//! digit.
//
// Specification: company numbers of the Israeli Corporations Authority are 9 digits, the first being 5 for
// companies, and the rightmost digit is a Luhn check digit.
// Source: https://meta.cdq.com/DataModel:CDQ/Business_Partner/Identifier/IL_VAT (and
// https://en.wikipedia.org/wiki/Luhn_algorithm)

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators; ASCII (or full-width)
    // digits only.
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 9 && number.iter().all(char::is_ascii_digit))?;
    ensure(number[0] == '5')?;
    luhn::validate(&number).map(|_| ())
}
