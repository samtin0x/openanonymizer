// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ru.inn`: the Russian taxpayer number (INN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    if number.len() == 10 {
        let c = weighted_sum(&[2, 4, 10, 3, 5, 9, 4, 6, 8], &number)? % 11 % 10;
        ensure(is_digit_of(number[9], c))
    } else if number.len() == 12 {
        let d1 = weighted_sum(&[7, 2, 4, 10, 3, 5, 9, 4, 6, 8], &number)? % 11 % 10;
        let mut x = number[..10].to_vec();
        x.push(alphabet_char("0123456789", d1));
        let d2 = weighted_sum(&[3, 7, 2, 4, 10, 3, 5, 9, 4, 6, 8], &x)? % 11 % 10;
        ensure(number[10..].is(&format!("{d1}{d2}")))
    } else {
        Err(Invalid::Number)
    }
}
