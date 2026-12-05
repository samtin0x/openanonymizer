// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.tr.tckimlik`: the Turkish personal identification number (T.C. Kimlik No.).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, ""));
    if !is_digits(&number) || number[0] == '0' {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 11)?;
    let mut a = 0;
    let mut b = 0;
    for (i, &c) in number[..9].iter().enumerate() {
        let d = digit_value(c)?;
        a += [3, 1][i % 2] * d;
        b += d;
    }
    let c1 = (10 - a).rem_euclid(10);
    let c2 = (c1 + b) % 10;
    ensure(number[9..].is(&format!("{c1}{c2}")))
}
