// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ie.vat`: the Irish VAT number, and its check character (shared with the PPS number).

use crate::prelude::*;

const A: &str = "WABCDEFGHIJKLMNOPQRSTUV";

/// Where the characters after the seventh occur in [`A`]: 0 when there are none, the letter's position for one,
/// and the run's position for more.
fn position_in_alphabet(part: &[char]) -> Result<i64> {
    let alphabet: Vec<char> = A.chars().collect();
    let position = if part.is_empty() { Some(0) } else { alphabet.windows(part.len()).position(|w| w == part) };
    position.and_then(|p| i64::try_from(p).ok()).ok_or(Invalid::Malformed)
}

fn compact(v: &[char]) -> Vec<char> {
    let number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("IE") {
        number.after(2).to_vec()
    } else {
        number
    }
}

/// `stdnum.ie.vat.calc_check_digit`
pub(crate) fn calc_check_digit(v: &[char]) -> Result<char> {
    let number = pad_zeros(&compact(v), 7);
    let mut s = 0;
    for (i, &c) in (0i64..).zip(number.head(7).iter()) {
        s += (8 - i) * digit_value(c)?;
    }
    s += 9 * position_in_alphabet(number.after(7))?;
    Ok(alphabet_char(A, s % 23))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    ensure(is_digits(number.head(1)) && is_digits(number.span(2, 7)))?;
    ensure(number.after(7).iter().all(|&c| A.contains(c)))?;
    ensure(matches!(number.len(), 8 | 9))?;
    if is_digits(&number[..7]) {
        // the old format, or the new one with a second letter
        let mut x = number[..7].to_vec();
        x.extend_from_slice(&number[8..]);
        ensure(number[7] == calc_check_digit(&x)?)
    } else if "ABCDEFGHIJKLMNOPQRSTUVWXYZ+*".contains(number[1]) {
        // the old format with a letter or symbol in second position
        let mut x = number[2..7].to_vec();
        x.push(number[0]);
        ensure(number[7] == calc_check_digit(&x)?)
    } else {
        Err(Invalid::Number)
    }
}
