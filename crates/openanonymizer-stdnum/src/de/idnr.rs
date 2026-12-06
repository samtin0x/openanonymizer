// SPDX-License-Identifier: BUSL-1.1
//! `de.idnr`: the German tax identification number (steuerliche Identifikationsnummer, `IdNr`), 11 digits.
//!
//! Source: § 139b Abgabenordnung, as summarised at <https://de.wikipedia.org/wiki/Steuerliche_Identifikationsnummer>:
//! eleven digits, the first not 0; in the first ten digits exactly one digit occurs twice or (since 2016) three
//! times; the eleventh digit is an ISO/IEC 7064 MOD 11,10 check digit. The rule that a tripled digit may not fill
//! three adjacent places is not applied: the fixture accepts such numbers.

use crate::checksum::mod11::mod_11_10;
use crate::prelude::*;

/// The repetition rule over the first ten digits.
fn repetition_ok(body: &[char]) -> bool {
    let mut counts = [0usize; 10];
    for &c in body {
        if let Some(d) = c.to_digit(10) {
            counts[d as usize] += 1;
        }
    }
    let repeated: Vec<usize> = counts.iter().copied().filter(|&n| n > 1).collect();
    matches!(repeated[..], [2 | 3])
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the fixture: spaces, hyphens, dots and slashes are written between digit
    // groups and are dropped, as is surrounding white space.
    let number = trim(&clean(v, " -./"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    ensure(number[0] != '0')?;
    ensure(repetition_ok(&number[..10]))?;
    mod_11_10(&number)
}
