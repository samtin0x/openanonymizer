// SPDX-License-Identifier: BUSL-1.1
//! `py.ruc`: the Paraguayan taxpayer number (Registro Único de Contribuyentes), a base number followed by a check
//! digit (`DV`), usually written with a hyphen before it.
//!
//! Source: Dirección Nacional de Ingresos Tributarios (formerly SET), the e-Kuatia/SIFEN technical documentation,
//! <https://www.dnit.gov.py/web/e-kuatia/documentacion-tecnica>: the check digit is computed modulo 11, the digits of
//! the base number weighted from the right by 2, 3, 4 and so on up to 11 (then 2 again); a remainder above 1 gives
//! 11 minus the remainder, a remainder of 0 or 1 gives 0.
//!
//! Input handling (from the recorded verdicts): spaces and hyphens are separators, white space around the number
//! is ignored, and the number has 2 to 9 digits with the check digit.

use crate::prelude::*;

/// The modulo 11 check digit of `base`.
fn check_digit(base: &[char]) -> Result<i64> {
    let mut sum = 0;
    let mut weight = 2;
    for &c in base.iter().rev() {
        sum += weight * digit_value(c)?;
        weight = if weight == 11 { 2 } else { weight + 1 };
    }
    let remainder = sum % 11;
    Ok(if remainder > 1 { 11 - remainder } else { 0 })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number) && (2..=9).contains(&number.len()))?;
    ensure(is_digit_of(number.last_char()?, check_digit(number.drop_last(1))?))
}
