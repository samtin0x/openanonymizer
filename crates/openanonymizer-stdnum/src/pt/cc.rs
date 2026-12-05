// SPDX-License-Identifier: BUSL-1.1
//! `pt.cc`: the document number of the Portuguese citizen card (Cartão de Cidadão): the civil identification number
//! and its check digit, a two-character card version and a final check digit.
//!
//! Source: Agência para a Modernização Administrativa, "Validação de Número de Documento do Cartão de Cidadão",
//! <https://www.autenticacao.gov.pt/documents/20126/115760/Valida%C3%A7%C3%A3o+de+N%C3%BAmero+de+Documento+do+Cart%C3%A3o+de+Cidad%C3%A3o.pdf>:
//! digits keep their value and letters count A = 10 to Z = 35; from the right, every second value is doubled and
//! has 9 subtracted when it exceeds 9; the number is valid when the sum is a multiple of 10.
//!
//! Input handling (from the recorded verdicts): spaces are separators, white space around the number is ignored
//! and the version letters may be lower case; the civil number may have any number of digits (at least one) and
//! the version may contain digits.

use crate::prelude::*;

/// A character's value: 0-9 for the digits, 10-35 for the letters A-Z.
fn value(c: char) -> Result<i64> {
    match c {
        '0'..='9' | 'A'..='Z' => Ok(i64::from(c.to_digit(36).ok_or(Invalid::Malformed)?)),
        _ => Err(Invalid::Malformed),
    }
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " ")));
    // Digits, a version of two letters or digits, a check digit.
    ensure(number.len() >= 4)?;
    let (civil, rest) = number.split_at(number.len() - 3);
    ensure(civil.iter().all(char::is_ascii_digit))?;
    ensure(rest[..2].iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()))?;
    ensure(rest[2].is_ascii_digit())?;
    let mut sum = 0;
    for (i, &c) in number.iter().rev().enumerate() {
        let mut x = value(c)?;
        if i % 2 == 1 {
            x *= 2;
            if x > 9 {
                x -= 9;
            }
        }
        sum += x;
    }
    ensure(sum % 10 == 0)
}
