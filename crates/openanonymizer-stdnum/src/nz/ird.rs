// SPDX-License-Identifier: BUSL-1.1
//! `nz.ird`: the New Zealand Inland Revenue (IRD) number, an 8- or 9-digit number ending in a check digit.
//!
//! Source: Inland Revenue, "Payroll calculations and business rules specification" (1 April 2025 to 31 March 2026),
//! section 6 "Inland Revenue (IRD) Number validation", and the notice raising the upper limit to 200,000,000:
//! <https://www.ird.govt.nz/updates/news-folder/2026/increase-to-ird-number-validation-upper-limit>.
//!
//! Input handling (from the recorded verdicts): spaces and hyphens are separators, white space around the number is
//! ignored, an optional `NZ` prefix is not accepted.

use crate::prelude::*;

/// The specification's primary and secondary weight factors for the eight-digit base number.
const PRIMARY: [i64; 8] = [3, 2, 7, 6, 5, 4, 3, 2];
const SECONDARY: [i64; 8] = [7, 4, 3, 2, 5, 2, 7, 6];

/// Step 3 or 4 of the specification: 0 when the weighted sum is divisible by 11, else 11 minus the remainder.
fn check_digit(base: &[char], weights: &[i64]) -> Result<i64> {
    let remainder = weighted_sum(weights, base)? % 11;
    Ok(if remainder == 0 { 0 } else { 11 - remainder })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number) && matches!(number.len(), 8 | 9))?;
    // Step 1: the issued range.
    let value = number.parse_i64()?;
    ensure_component((10_000_000..=200_000_000).contains(&value))?;
    // Step 2: the base number without its check digit, padded to eight digits.
    let base = pad_zeros(number.drop_last(1), 8);
    let mut check = check_digit(&base, &PRIMARY)?;
    if check == 10 {
        check = check_digit(&base, &SECONDARY)?;
    }
    ensure(is_digit_of(number.last_char()?, check))
}
