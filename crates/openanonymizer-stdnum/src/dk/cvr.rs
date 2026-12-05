// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.dk.cvr`: the Danish company register number (CVR), also the VAT number.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.,/:")));
    if number.starts_with_str("DK") {
        number = number.after(2).to_vec();
    }
    if !is_digits(&number) || number[0] == '0' {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 8)?;
    ensure(weighted_sum(&[2, 7, 6, 5, 4, 3, 2, 1], &number)? % 11 == 0)
}
