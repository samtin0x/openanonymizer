// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.jp.cn`: the Japanese corporate number.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "- "));
    ensure(number.len() == 13)?;
    ensure(is_digits(&number))?;
    let mut s = 0;
    for (i, &c) in number[1..].iter().rev().enumerate() {
        s += [1, 2][i % 2] * digit_value(c)?;
    }
    ensure(is_digit_of(number[0], 9 - s % 9))
}
