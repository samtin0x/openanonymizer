// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pt.cc`: the Portuguese citizen card number (Cartão de Cidadão).

use crate::prelude::*;

const A: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " ")));
    // ^\d*[A-Z0-9]{2}\d$
    let n = number.len();
    let az = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit();
    let ok = n >= 3
        && number[..n - 3].iter().all(|&c| is_decimal(c))
        && az(number[n - 3])
        && az(number[n - 2])
        && is_decimal(number[n - 1]);
    ensure(ok)?;
    let mut sum = 0i64;
    for (position, &c) in number[..n - 1].iter().rev().enumerate() {
        let value = index_in(A, c)?;
        sum += if position % 2 == 0 {
            let doubled = value * 2;
            if doubled > 9 {
                doubled - 9
            } else {
                doubled
            }
        } else {
            value
        };
    }
    ensure(is_digit_of(number[n - 1], (10 - sum).rem_euclid(10)))
}
