// SPDX-License-Identifier: BUSL-1.1
//! `ca.bc_phn`: the British Columbia Personal Health Number (PHN).
//!
//! Source: BC Ministry of Health, Conformance Standards Volume 4B, section 3.0 "PHN Check Digit Number Validation
//! Routine"
//! (<https://www2.gov.bc.ca/assets/gov/health/practitioner-pro/software-development-guidelines/conformance-standards/vol-4b-app-rules-pcr.pdf>):
//! ten digits, the first a 9; digits 2 to 9 are weighted 2 4 8 5 10 9 7 3, and the tenth digit is 11 minus that
//! sum modulo 11.
//!
//! Input handling (from the fixture records): spaces and hyphens are separators and white space around the
//! number is ignored. The spec calls a result of 11 invalid; the fixture accepts it as check digit 0.

use crate::prelude::*;

const WEIGHTS: [i64; 8] = [2, 4, 8, 5, 10, 9, 7, 3];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number) && number.len() == 10 && number.starts_with_str("9"))?;
    // A remainder of 0 gives the check digit 0 (as the fixture records show); a remainder of 1 has no check digit.
    let check = (11 - weighted_sum(&WEIGHTS, number.span(1, 9))? % 11) % 11;
    ensure(is_digit_of(number.last_char()?, check))
}
