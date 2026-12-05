// SPDX-License-Identifier: BUSL-1.1
//! `ua.rntrc`: the Ukrainian taxpayer card registration number (РНОКПП), 10 digits ending in a check digit.
//!
//! Source: <https://uk.wikipedia.org/wiki/Реєстраційний_номер_облікової_картки_платника_податків>: the first nine
//! digits weighted -1, 5, 7, 9, 4, 6, 10, 5, 7 and summed; the check digit is the sum modulo 11, with 10 becoming 0.
//! Input handling inferred from the recorded verdicts: spaces (and their Unicode variants) are separators,
//! surrounding white space is ignored, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 10 && number.iter().all(char::is_ascii_digit))?;
    let sum = weighted_sum(&[-1, 5, 7, 9, 4, 6, 10, 5, 7], &number)?;
    ensure(is_digit_of(number[9], sum.rem_euclid(11) % 10))
}
