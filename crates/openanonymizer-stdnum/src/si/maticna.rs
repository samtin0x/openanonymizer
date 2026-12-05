// SPDX-License-Identifier: BUSL-1.1
//! `si.maticna`: the Slovenian business register number (matična številka), 7 digits with an optional 3-character
//! unit code.
//!
//! Source: Uredba o vodenju in vzdrževanju poslovnega registra Slovenije (Uradni list RS 1995 and 2006,
//! <https://www.uradni-list.si/glasilo-uradni-list-rs/vsebina/2006-01-5175/uredba-o-vodenju-in-vzdrzevanju-poslovnega-registra-slovenije>):
//! a six-digit serial number, a modulus-11 control digit in seventh place (digits weighted 7, 6, 5, 4, 3, 2; the
//! control digit is 11 minus the remainder, 0 for a remainder of 1, and a remainder of 0 is never issued), then
//! three characters for the part of the business entity (000 for the entity itself).
//! Input handling inferred from the recorded verdicts: spaces and dots (and their Unicode variants) are separators,
//! surrounding white space is ignored, letters are case-insensitive, the unit code is a letter or digit followed by
//! two digits, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " .")));
    ensure(number.len() == 7 || number.len() == 10)?;
    ensure(number.head(7).iter().all(char::is_ascii_digit))?;
    if number.len() == 10 {
        let unit = number.after(7);
        ensure(
            (unit[0].is_ascii_uppercase() || unit[0].is_ascii_digit()) && unit[1..].iter().all(char::is_ascii_digit),
        )?;
    }
    let remainder = weighted_sum(&[7, 6, 5, 4, 3, 2], &number)? % 11;
    ensure(remainder != 0 && is_digit_of(number[6], (11 - remainder) % 10))
}
