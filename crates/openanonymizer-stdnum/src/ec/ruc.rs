// SPDX-License-Identifier: BUSL-1.1
//! `ec.ruc`: the Ecuadorian taxpayer registry number (Registro Único de Contribuyentes, RUC), 13 digits.
//!
//! Source: the OECD summary of Ecuador's TIN, after article 3 of the regulation of the RUC law
//! (<https://www.oecd.org/tax/automatic-exchange/crs-implementation-and-assistance/tax-identification-numbers/Ecuador-TIN.pdf>):
//! a natural person's RUC is the 10-digit cédula followed by an establishment number; a private company's has 9 as
//! third digit and a check digit in tenth place; a public entity's has 6 as third digit and a check digit in ninth
//! place. The OECD note does not give the company check digits: they are the modulo-11 digits documented for the
//! SRI (coefficients 4,3,2,7,6,5,4,3,2 and 3,2,7,6,5,4,3,2; 11 minus the remainder, 0 for remainder 0), as the
//! fixture confirms.

use super::ci;
use crate::prelude::*;

/// Modulo 11 over the digits with `weights`: the check digit is 11 minus the remainder (0 for remainder 0); a
/// remainder of 1 leaves no valid digit.
fn mod11_ok(number: &[char], weights: &[i64], check: char) -> Result<bool> {
    let r = weighted_sum(weights, number)? % 11;
    Ok(is_digit_of(check, if r == 0 { 0 } else { 11 - r }))
}

/// A natural person: a valid cédula in the first ten digits (the third-digit rule aside) and an establishment
/// number other than 000.
fn natural_ok(number: &[char]) -> Result<bool> {
    Ok(is_digit_of(number[9], ci::check_digit(number)?) && !number[10..].iter().all(|&c| c == '0'))
}

/// A public entity: check digit in ninth place, then a four-digit establishment number other than 0000.
fn public_ok(number: &[char]) -> Result<bool> {
    Ok(mod11_ok(&number[..8], &[3, 2, 7, 6, 5, 4, 3, 2], number[8])? && !number[9..].iter().all(|&c| c == '0'))
}

/// A private company: check digit in tenth place, then a three-digit establishment number other than 000.
fn private_ok(number: &[char]) -> Result<bool> {
    Ok(mod11_ok(&number[..9], &[4, 3, 2, 7, 6, 5, 4, 3, 2], number[9])? && !number[10..].iter().all(|&c| c == '0'))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Spaces and hyphens between digit groups are dropped (fixture).
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 13)?;
    ensure_component(ci::province_ok(&number))?;
    match number[2] {
        '0'..='5' => ensure(natural_ok(&number)?),
        // Public entity. The fixture also accepts a third digit 6 on a number that passes as a natural person's.
        '6' => ensure(public_ok(&number)? || natural_ok(&number)?),
        // Private company. The fixture also accepts a third digit 9 with the public entities' check digit.
        '9' => ensure(private_ok(&number)? || public_ok(&number)?),
        _ => Err(Invalid::Component),
    }
}
