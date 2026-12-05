// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.nl.bsn`: the Dutch citizen service number (BSN).

use crate::prelude::*;

/// stdnum.nl.bsn.compact
pub(crate) fn compact(v: &[char]) -> Vec<char> {
    pad_zeros(&trim(&clean(v, " -.")), 9)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 9)?;
    let mut s = 0;
    for (i, &c) in (0i64..).zip(number[..8].iter()) {
        s += (9 - i) * digit_value(c)?;
    }
    ensure((s - digit_value(number[8])?).rem_euclid(11) == 0)
}
