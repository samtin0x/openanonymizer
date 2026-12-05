// SPDX-License-Identifier: BUSL-1.1
//! `es.ccc`: the Spanish bank account code (Código Cuenta Cliente, CCC), 20 digits.
//!
//! Source: <https://es.wikipedia.org/wiki/C%C3%B3digo_cuenta_cliente>: entity (4 digits), office (4), two control
//! digits and the account number (10). The first control digit covers `00` + entity + office, the second the
//! account number, each with the weights 1, 2, 4, 8, 5, 10, 9, 7, 3, 6: 11 minus the sum modulo 11, where 11
//! becomes 0 and 10 becomes 1.

use crate::prelude::*;

/// One control digit of ten digits.
fn control_digit(ten: &[char]) -> Result<i64> {
    let d = 11 - weighted_sum(&[1, 2, 4, 8, 5, 10, 9, 7, 3, 6], ten)? % 11;
    Ok(match d {
        11 => 0,
        10 => 1,
        d => d,
    })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 20)?;
    let mut office = vec!['0', '0'];
    office.extend_from_slice(&number[..8]);
    ensure(is_digit_of(number[8], control_digit(&office)?))?;
    ensure(is_digit_of(number[9], control_digit(&number[10..])?))
}
