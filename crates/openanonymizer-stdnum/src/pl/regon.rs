// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pl.regon`: the Polish business register number (REGON).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(is_digits(&number))?;
    ensure(number.len() == 9 || number.len() == 14)?;
    let calc = |n: &[char]| -> Result<i64> {
        let w: &[i64] = if n.len() == 8 { &[8, 9, 2, 3, 4, 5, 6, 7] } else { &[2, 4, 8, 5, 0, 9, 7, 3, 6, 1, 2, 4, 8] };
        Ok(weighted_sum(w, n)? % 11 % 10)
    };
    ensure(is_digit_of(number.last_char()?, calc(number.drop_last(1))?))?;
    if number.len() == 14 {
        ensure(is_digit_of(number[8], calc(&number[..8])?))?;
    }
    Ok(())
}
