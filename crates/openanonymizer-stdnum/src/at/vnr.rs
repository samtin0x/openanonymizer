// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.at.vnr`: the Austrian social insurance number (VNR).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = clean(v, " ");
    if !is_digits(&number) || number.starts_with_str("0") {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 10)?;
    let s = weighted_sum(&[3, 7, 9, 0, 5, 8, 4, 2, 1, 6], &number)? % 11;
    ensure(is_digit_of(number.char_at(3)?, s))
}
