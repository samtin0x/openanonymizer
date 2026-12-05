// SPDX-License-Identifier: BUSL-1.1
//! `pl.regon`: the Polish business register number (REGON), 9 digits for an entity or 14 for a local unit.
//!
//! Source: Rozporządzenie Rady Ministrów z dnia 30 listopada 2015 r. w sprawie sposobu i metodologii prowadzenia i
//! aktualizacji krajowego rejestru urzędowego podmiotów gospodarki narodowej (Dz.U. 2015 poz. 2009), and GUS's
//! description of the number, <https://bip.stat.gov.pl/dzialalnosc-statystyki-publicznej/rejestr-regon/>: the 14-digit
//! number of a local unit is the 9-digit number of its entity, a 4-digit unit number and a check digit; the check
//! digit is the sum of the digits weighted 8, 9, 2, 3, 4, 5, 6, 7 (9 digits) or 2, 4, 8, 5, 0, 9, 7, 3, 6, 1, 2, 4,
//! 8 (14 digits) modulo 11, with a remainder of 10 written 0.
//!
//! Input handling (from the recorded verdicts): spaces and hyphens are separators and white space around the
//! number is ignored.

use crate::prelude::*;

const WEIGHTS_9: [i64; 8] = [8, 9, 2, 3, 4, 5, 6, 7];
const WEIGHTS_14: [i64; 13] = [2, 4, 8, 5, 0, 9, 7, 3, 6, 1, 2, 4, 8];

/// The last digit is the weighted sum of the others modulo 11, with 10 written 0.
fn has_check_digit(number: &[char], weights: &[i64]) -> Result<bool> {
    let check = weighted_sum(weights, number)? % 11 % 10;
    Ok(is_digit_of(number.last_char()?, check))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    match number.len() {
        9 => ensure(has_check_digit(&number, &WEIGHTS_9)?),
        14 => {
            ensure(has_check_digit(&number, &WEIGHTS_14)?)?;
            // The first nine digits are the entity's own REGON.
            ensure(has_check_digit(number.head(9), &WEIGHTS_9)?)
        }
        _ => Err(Invalid::Number),
    }
}
