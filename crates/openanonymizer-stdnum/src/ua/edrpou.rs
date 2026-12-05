// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ua.edrpou`: the Ukrainian legal entity identifier (ЄДРПОУ).

use crate::prelude::*;

fn check_digit(number: &[char]) -> Result<i64> {
    let mut weights: Vec<i64> =
        if "345".contains(number[0]) { vec![7, 1, 2, 3, 4, 5, 6] } else { vec![1, 2, 3, 4, 5, 6, 7] };
    let total = weighted_sum(&weights, number)?;
    if total % 11 < 10 {
        return Ok(total % 11);
    }
    for w in &mut weights {
        *w += 2;
    }
    Ok(weighted_sum(&weights, number)? % 11 % 10)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 8)?;
    ensure(is_digits(&number))?;
    ensure(is_digit_of(number[7], check_digit(&number)?))
}
