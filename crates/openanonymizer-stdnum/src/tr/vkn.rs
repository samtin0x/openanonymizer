// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.tr.vkn`: the Turkish tax number (VKN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, ""));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    let mut s: i64 = 0;
    for (i, &c) in (1u32..).zip(number[..9].iter().rev()) {
        let c1 = (digit_value(c)? + i64::from(i)) % 10;
        if c1 != 0 {
            let c2 = (c1 * 2i64.pow(i)) % 9;
            s += if c2 == 0 { 9 } else { c2 };
        }
    }
    ensure(is_digit_of(number[9], (10 - s).rem_euclid(10)))
}
