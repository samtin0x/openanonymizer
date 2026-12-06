// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.ro.cui`: the Romanian company identifier (CUI / CIF).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("RO") {
        number = number.after(2).to_vec();
    }
    if !is_digits(&number) || number[0] == '0' {
        return Err(Invalid::Number);
    }
    ensure((2..=10).contains(&number.len()))?;
    let body = pad_zeros(number.drop_last(1), 9);
    let check = 10 * weighted_sum(&[7, 5, 3, 2, 1, 7, 5, 3, 2], &body)?;
    ensure(is_digit_of(number.last_char()?, check % 11 % 10))
}
