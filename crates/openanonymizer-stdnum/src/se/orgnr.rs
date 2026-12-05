// SPDX-License-Identifier: BUSL-1.1
//! `se.orgnr`: the Swedish organisation number (organisationsnummer), 10 digits ending in a Luhn check digit.
//!
//! Source: Skatteverket, "Organisationsnummer" (SKV 709),
//! <https://www.skatteverket.se/foretag/drivaforetag/startaochregistrera/organisationsnummer.4.361dc8c15312eff6fd235d1.html>:
//! ten digits `NNNNNN-NNNN`, the last a check digit computed with the modulus 10 (Luhn) method.
//!
//! Input handling (from the recorded verdicts): spaces, hyphens and full stops are separators and white space around
//! the number is ignored.

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(is_digits(&number) && number.len() == 10)?;
    luhn::validate(&number).map(|_| ())
}
