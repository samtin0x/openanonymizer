// SPDX-License-Identifier: BUSL-1.1
//! `me.pib`: the Montenegrin tax identification number (PIB, poreski identifikacioni broj), 8 digits.
//
// Source: Poreska uprava Crne Gore, PIB format, as summarised in
// https://lookuptax.com/docs/tax-identification-number/montenegro-tax-id-guide : the first seven digits are
// weighted 8,7,6,5,4,3,2; the check digit is 11 minus the sum modulo 11, written 0 when that is 10 or 11.
// Input handling (from the recorded verdicts): spaces are removed, nothing else is (not even surrounding line
// breaks).

use crate::prelude::*;

const WEIGHTS: [i64; 7] = [8, 7, 6, 5, 4, 3, 2];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = clean(v, " ");
    ensure(number.len() == 8 && is_digits(&number))?;
    let check = (11 - weighted_sum(&WEIGHTS, &number)? % 11) % 11 % 10;
    ensure(is_digit_of(number.char_at(7)?, check))
}
