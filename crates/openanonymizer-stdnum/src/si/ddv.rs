// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.si.ddv`: the Slovenian VAT number (ID za DDV).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("SI") {
        number = number.after(2).to_vec();
    }
    if !is_digits(&number) || number[0] == '0' {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 8)?;
    let check = 11 - weighted_sum(&[8, 7, 6, 5, 4, 3, 2], &number)? % 11;
    ensure(is_digit_of(number[7], if check == 10 { 0 } else { check }))
}
