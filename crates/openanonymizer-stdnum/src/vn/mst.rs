// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.vn.mst`: the Vietnamese tax number (MST).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(number.len() == 10 || number.len() == 13)?;
    ensure(is_digits(&number))?;
    ensure_component(!number[2..9].is("0000000"))?;
    ensure_component(!(number.len() == 13 && number[10..].is("000")))?;
    let t = weighted_sum(&[31, 29, 23, 19, 17, 13, 7, 5, 3], &number)?;
    ensure(is_digit_of(number[9], 10 - t % 11))
}
