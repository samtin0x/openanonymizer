// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.gr.vat`: the Greek VAT number (AFM).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -./:")));
    if number.starts_with_str("EL") || number.starts_with_str("GR") {
        number = number.after(2).to_vec();
    }
    if number.len() == 8 {
        number.insert(0, '0');
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 9)?;
    let mut ck: i128 = 0;
    for &c in &number[..8] {
        ck = ck * 2 + i128::from(digit_value(c)?);
    }
    ensure(is_digit_of(number[8], (ck * 2 % 11 % 10) as i64))
}
