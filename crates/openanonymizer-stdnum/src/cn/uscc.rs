// SPDX-License-Identifier: BUSL-1.1
//! `cn.uscc`: the Chinese Unified Social Credit Code (统一社会信用代码) of companies and other organisations.
//!
//! Source: the national standard GB 32100-2015 (<https://commons.wikimedia.org/wiki/File:GB_32100-2015.pdf>), as
//! described in <https://zh.wikipedia.org/wiki/统一社会信用代码>: 18 characters from 0-9 and A-Z without I, O, S, V
//! and Z; a registration authority code, an organisation category, a six-digit administrative division code, a
//! nine-character organisation code and a check character (ISO 7064 MOD 31-3: 31 minus the sum of the values
//! weighted 3^(i-1) mod 31, modulo 31).
//!
//! Input handling (from the fixture records): spaces and hyphens are separators, white space around the code is
//! ignored and letters may be lower case.

use crate::prelude::*;

const ALPHABET: &str = "0123456789ABCDEFGHJKLMNPQRTUWXY";

const WEIGHTS: [i64; 17] = [1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, " -")));
    ensure(number.len() == 18)?;
    // Characters 3 to 8 are the administrative division code of GB/T 2260: digits.
    ensure(is_digits(number.span(2, 8)))?;
    let mut sum = 0;
    for (w, &c) in WEIGHTS.iter().zip(number.head(17)) {
        sum += w * index_in(ALPHABET, c).map_err(|_| Invalid::Number)?;
    }
    ensure(index_in(ALPHABET, number.last_char()?).is_ok())?;
    ensure(alphabet_char(ALPHABET, (31 - sum % 31) % 31) == number.last_char()?)
}
