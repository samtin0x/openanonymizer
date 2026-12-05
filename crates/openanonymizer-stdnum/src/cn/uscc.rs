// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.cn.uscc`: the Chinese unified social credit code (USCC).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    const A: &str = "0123456789ABCDEFGHJKLMNPQRTUWXY";
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() == 18)?;
    ensure(is_digits(number.head(8)))?;
    ensure(number[8..].iter().all(|&c| A.contains(c)))?;
    let w = [1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28];
    let mut total = 0i64;
    for (c, w) in number.iter().zip(w.iter()) {
        total += index_in(A, *c)? * w;
    }
    ensure(number[17] == alphabet_char(A, (31 - total).rem_euclid(31)))
}
