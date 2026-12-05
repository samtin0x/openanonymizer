// SPDX-License-Identifier: BUSL-1.1
//! `ar.cuit`: the Argentine tax identification code (CUIT, Clave Única de Identificación Tributaria).
//!
//! Source: <https://es.wikipedia.org/wiki/Clave_%C3%9Anica_de_Identificaci%C3%B3n_Tributaria> (AFIP's rules): 11
//! digits, a two-digit type (20, 23, 24, 25, 26, 27 people; 30, 33, 34 companies), an eight-digit body and a check
//! digit: the first ten digits weighted 5 4 3 2 7 6 5 4 3 2, summed modulo 11; a remainder of 0 gives 0, of 1
//! gives 9 (the case where AFIP moves the type to 23/33), otherwise 11 minus the remainder.
//!
//! Input handling (from the fixture records): the types 50, 51 and 55 are accepted too, spaces and hyphens are
//! separators, white space around the number is ignored and full-width digits are read as digits.

use crate::prelude::*;

const TYPES: [&str; 12] = ["20", "23", "24", "25", "26", "27", "30", "33", "34", "50", "51", "55"];

const WEIGHTS: [i64; 10] = [5, 4, 3, 2, 7, 6, 5, 4, 3, 2];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number) && number.len() == 11)?;
    ensure(TYPES.iter().any(|t| number.starts_with_str(t)))?;
    let check = match 11 - weighted_sum(&WEIGHTS, &number)? % 11 {
        11 => 0,
        10 => 9,
        c => c,
    };
    ensure(is_digit_of(number.last_char()?, check))
}
