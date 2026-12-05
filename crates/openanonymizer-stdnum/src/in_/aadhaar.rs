// SPDX-License-Identifier: BUSL-1.1
//! `in.aadhaar`: the Indian Aadhaar number issued by UIDAI, 12 digits ending in a Verhoeff check digit.
//
// Specification: UIDAI issues the Aadhaar number as a 12-digit random number whose last digit is a Verhoeff check
// digit; numbers do not start with 0 or 1.
// Source: https://uidai.gov.in/en/my-aadhaar/about-your-aadhaar.html (and
// https://en.wikipedia.org/wiki/Aadhaar, https://en.wikipedia.org/wiki/Verhoeff_algorithm)

use crate::checksum::verhoeff;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators; ASCII (or full-width)
    // digits only.
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 12 && number.iter().all(char::is_ascii_digit))?;
    ensure(!matches!(number[0], '0' | '1'))?;
    verhoeff::validate(&number)
}
