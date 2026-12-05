// SPDX-License-Identifier: BUSL-1.1
//! `in.pan`: the Indian Permanent Account Number, five letters, four digits and a letter.
//
// Specification: the Income Tax Department's PAN is three letters (AAA-ZZZ), a letter for the holder's status (A
// association of persons, B body of individuals, C company, F firm, G government, H Hindu undivided family, J
// artificial juridical person, L local authority, P individual, T trust), a letter of the holder's name, four
// digits and a final letter.
// Source: https://www.incometaxindia.gov.in/w/how-pan-is-formed-and-how-it-gets-its-unique-identity- (and
// https://en.wikipedia.org/wiki/Permanent_account_number)

use crate::prelude::*;

/// The holder-status letters of the fourth character; K is accepted as well, as the recorded verdicts show.
const HOLDER_TYPES: &str = "ABCFGHJKLPT";

/// The ten characters are a PAN's layout (upper-case ASCII letters and digits).
pub(crate) fn is_pan(number: &[char]) -> bool {
    number.len() == 10
        && number.iter().enumerate().all(|(i, c)| match i {
            5..=8 => c.is_ascii_digit(),
            3 => HOLDER_TYPES.contains(*c),
            _ => c.is_ascii_uppercase(),
        })
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and hyphens are separators, letters may be lower
    // case.
    let number = to_upper(&trim(&clean(v, " -")));
    ensure(is_pan(&number))
}
