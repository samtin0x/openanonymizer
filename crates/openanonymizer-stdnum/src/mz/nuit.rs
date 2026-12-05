// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.mz.nuit`: the Mozambican taxpayer number (NUIT).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(number.len() == 9)?;
    ensure(is_digits(&number))?;
    let check = weighted_sum(&[8, 9, 4, 5, 6, 7, 8, 9], &number)? % 11;
    ensure(number[8] == alphabet_char("01234567891", check))
}
