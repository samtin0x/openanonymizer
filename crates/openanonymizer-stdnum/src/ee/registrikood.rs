// SPDX-License-Identifier: BUSL-1.1
//! `ee.registrikood`: the Estonian registry code of legal persons and state bodies, 8 digits.
//!
//! Source: the Estonian e-Business Register (<https://ariregister.rik.ee>), which assigns the 8-digit code, the last
//! digit being a check digit. No official description of the check digit was found: it is the modulo-11 algorithm
//! of the personal code (EVS 585, see `ee::ik`) over the first seven digits, and the accepted first digits are 1, 7,
//! 8 and 9, both as the fixture records.

use super::ik;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Spaces are dropped, as is surrounding white space (fixture).
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 8)?;
    ensure_component(matches!(number[0], '1' | '7' | '8' | '9'))?;
    ensure(is_digit_of(number[7], ik::calc_check_digit(number.head(7))?))
}
