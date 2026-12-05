// SPDX-License-Identifier: BUSL-1.1
//! `is.vsk`: the Icelandic VAT number (virðisaukaskattsnúmer, VSK), five or six digits.
//
// Specification: Iceland Revenue and Customs (Skatturinn) issues VAT numbers of five or six digits, without a check
// digit; the country prefix IS may precede them.
// Source: https://www.skatturinn.is/fyrirtaekjaskra/leit (and
// https://en.wikipedia.org/wiki/VAT_identification_number)

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces are the one separator; ASCII (or full-width)
    // digits only.
    let number = to_upper(&trim(&clean(v, " ")));
    let number = number.strip_prefix(&['I', 'S']).unwrap_or(&number);
    ensure(matches!(number.len(), 5 | 6) && number.iter().all(char::is_ascii_digit))
}
