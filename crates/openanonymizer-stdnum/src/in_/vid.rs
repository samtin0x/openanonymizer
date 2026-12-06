// SPDX-License-Identifier: BUSL-1.1
//! `in.vid`: the Indian Aadhaar Virtual ID (VID), a revocable 16-digit number mapped to an Aadhaar number.
//
// Specification: UIDAI's Virtual ID is a 16-digit random number; like the Aadhaar number it ends in a Verhoeff
// check digit.
// Source: https://uidai.gov.in/en/contact-support/have-any-question/284-faqs/aadhaar-online-services/virtual-id-vid.html
// (and https://en.wikipedia.org/wiki/Verhoeff_algorithm)

use crate::checksum::verhoeff;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators; ASCII (or full-width)
    // digits only; and, as for Aadhaar numbers, no valid VID starts with 0 or 1.
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 16 && number.iter().all(char::is_ascii_digit))?;
    ensure(!matches!(number[0], '0' | '1'))?;
    verhoeff::validate(&number)
}
