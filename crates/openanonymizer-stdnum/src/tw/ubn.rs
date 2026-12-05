// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.tw.ubn`: the Taiwanese unified business number (UBN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 8)?;
    ensure(is_digits(&number))?;
    let w = [1, 2, 1, 2, 1, 2, 4, 1];
    let mut s = 0;
    for (w, &c) in w.iter().zip(number.iter()) {
        let p = w * digit_value(c)?;
        s += p / 10 + p % 10;
    }
    let s = s % 10;
    ensure(s == 0 || (s == 9 && number[6] == '7'))
}
