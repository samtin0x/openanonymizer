// SPDX-License-Identifier: BUSL-1.1
//! `no.orgnr`: the Norwegian organisation number (organisasjonsnummer), 9 digits ending in a modulus 11 check.
//
// Source: Brønnøysundregistrene, "Organisasjonsnummeret",
// https://www.brreg.no/om-oss/registrene-vare/om-enhetsregisteret/organisasjonsnummeret/ : the first eight digits
// are weighted 3,2,7,6,5,4,3,2; the check digit is 11 minus the sum modulo 11 (0 for 11), and a number whose check
// would be 10 is never issued.
// Input handling (from the recorded verdicts): spaces are separators and surrounding white space is ignored.

use crate::prelude::*;

const WEIGHTS: [i64; 8] = [3, 2, 7, 6, 5, 4, 3, 2];

/// Whether nine ASCII digits carry a correct organisation-number check digit.
pub(super) fn check_digit_ok(number: &[char]) -> Result<bool> {
    let check = (11 - weighted_sum(&WEIGHTS, number)? % 11) % 11;
    Ok(is_digit_of(number.char_at(8)?, check))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 9 && is_digits(&number))?;
    ensure(check_digit_ok(&number)?)
}
