// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.luhn`: the Luhn (mod 10) check digit, over any alphabet.

use crate::prelude::*;

const DIGITS: &str = "0123456789";

/// stdnum.luhn.checksum
pub(crate) fn checksum_in(v: &[char], alphabet: &str) -> Result<i64> {
    let n = i64::try_from(alphabet.chars().count()).map_err(|_| Invalid::Malformed)?;
    let mut vals = Vec::with_capacity(v.len());
    for &c in v.iter().rev() {
        vals.push(index_in(alphabet, c)?);
    }
    let mut s = 0;
    for (i, x) in vals.iter().enumerate() {
        if i % 2 == 0 {
            s += x;
        } else {
            let d = x * 2;
            s += d / n + d % n;
        }
    }
    Ok(s % n)
}

/// stdnum.luhn.checksum over the decimal digits
pub(crate) fn checksum(v: &[char]) -> Result<i64> {
    checksum_in(v, DIGITS)
}

/// stdnum.luhn.validate
pub(crate) fn validate(v: &[char]) -> Result<Vec<char>> {
    validate_in(v, DIGITS)
}

/// stdnum.luhn.validate over `alphabet`
pub(crate) fn validate_in(v: &[char], alphabet: &str) -> Result<Vec<char>> {
    if v.is_empty() {
        return Err(Invalid::Number);
    }
    let ck = checksum_in(v, alphabet).map_err(|_| Invalid::Number)?;
    ensure(ck == 0)?;
    Ok(v.to_vec())
}

/// `stdnum.luhn.calc_check_digit`
pub(crate) fn calc_check_digit(v: &[char]) -> Result<char> {
    let mut w = v.to_vec();
    w.push('0');
    let ck = checksum(&w)?;
    Ok(alphabet_char(DIGITS, (10 - ck) % 10))
}
