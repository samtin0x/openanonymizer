// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.ean`: GS1 / EAN article numbers (EAN-8, UPC-A, EAN-13, GTIN-14).

use crate::prelude::*;

fn calc_check_digit(v: &[char]) -> Result<i64> {
    let mut s = 0;
    for (i, &c) in v.iter().rev().enumerate() {
        s += [3, 1][i % 2] * digit_value(c)?;
    }
    Ok((10 - s).rem_euclid(10))
}

/// stdnum.ean.validate
pub(crate) fn validate(v: &[char]) -> Result<Vec<char>> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(matches!(number.len(), 14 | 13 | 12 | 8))?;
    ensure(is_digit_of(number.last_char()?, calc_check_digit(number.drop_last(1))?))?;
    Ok(number)
}
