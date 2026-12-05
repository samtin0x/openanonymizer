// SPDX-License-Identifier: BUSL-1.1
//! `mz.nuit`: the Mozambican tax number (NUIT, Número Único de Identificação Tributária), 9 digits.
//
// Source: Autoridade Tributária de Moçambique, NUIT FAQ, https://www.at.gov.mz/por/Perguntas-Frequentes2/NUIT
// (nine digits, the last a check digit). The authority publishes no check-digit formula; the one below was fitted
// to the recorded verdicts: the first eight digits weighted 8,9,4,5,6,7,8,9, summed modulo 11, and a remainder of
// 10 written as the digit 1.
// Input handling (from the recorded verdicts): spaces, hyphens and dots are separators and surrounding white
// space is ignored.

use crate::prelude::*;

const WEIGHTS: [i64; 8] = [8, 9, 4, 5, 6, 7, 8, 9];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(number.len() == 9 && is_digits(&number))?;
    let check = match weighted_sum(&WEIGHTS, &number)? % 11 {
        10 => 1,
        r => r,
    };
    ensure(is_digit_of(number.char_at(8)?, check))
}
