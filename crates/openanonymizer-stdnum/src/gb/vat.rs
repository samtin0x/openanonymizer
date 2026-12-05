// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.gb.vat`: the United Kingdom VAT number (also Northern Ireland, prefix XI).

use crate::prelude::*;

fn checksum(number: &[char]) -> Result<i64> {
    Ok(weighted_sum(&[8, 7, 6, 5, 4, 3, 2, 10, 1], number)? % 97)
}

/// A government department (GD, below 500) or a health authority (HA, 500 and above).
fn authority_ok(number: &[char], n: i64) -> Result<()> {
    if (number.starts_with_str("GD") && n < 500) || (number.starts_with_str("HA") && n >= 500) {
        Ok(())
    } else {
        Err(Invalid::Component)
    }
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("GB") || number.starts_with_str("XI") {
        number = number.after(2).to_vec();
    }
    let n = number.len();
    let head = number.head(6).text();
    if n == 5 {
        ensure(is_digits(&number[2..]))?;
        authority_ok(&number, number.after(2).parse_i64()?)
    } else if n == 11 && (head == "GD8888" || head == "HA8888") {
        ensure(is_digits(&number[6..]))?;
        let serial = number.span(6, 9).parse_i64()?;
        authority_ok(&number, serial)?;
        ensure(serial % 97 == number.span(9, 11).parse_i64()?)
    } else if n == 9 || n == 12 {
        ensure(is_digits(&number))?;
        let sum = checksum(&number[..9])?;
        if number.head(3).parse_i64()? >= 100 {
            ensure(matches!(sum, 0 | 42 | 55))
        } else {
            ensure(sum == 0)
        }
    } else {
        Err(Invalid::Number)
    }
}
