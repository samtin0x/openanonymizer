// SPDX-License-Identifier: BUSL-1.1
//! `fr.nir`: the French social security number (NIR), 13 characters followed by a two-digit control key.
//
// Specification: the NIR registered by INSEE is sex (1), year (2), month (2), department (2), commune (3) and order
// (3), then a key equal to 97 minus the 13-digit number modulo 97; for Corsica the departments 2A and 2B count as
// 19 and 18 in that computation.
// Source: https://fr.wikipedia.org/wiki/Num%C3%A9ro_de_s%C3%A9curit%C3%A9_sociale_en_France

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and dots separate groups, the Corsican letter may be
    // in either case, and only ASCII (or full-width) digits are read.
    let mut number = to_upper(&trim(&clean(v, " .")));
    ensure(number.len() == 15)?;
    // Corsica: 2A and 2B stand for 19 and 18 in the key computation
    let corsica = match number.span(5, 7) {
        ['2', 'A'] => Some('9'),
        ['2', 'B'] => Some('8'),
        _ => None,
    };
    if let Some(units) = corsica {
        number[5] = '1';
        number[6] = units;
    }
    ensure(number.iter().all(char::is_ascii_digit))?;
    let body = number.head(13).parse_i64()?;
    let key = number.after(13).parse_i64()?;
    ensure(key == 97 - body % 97)
}
