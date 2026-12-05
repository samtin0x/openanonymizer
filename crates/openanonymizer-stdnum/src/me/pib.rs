// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.me.pib`: the Montenegrin tax number (PIB).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = clean(v, " ");
    ensure(number.len() == 8)?;
    ensure(is_digits(&number))?;
    let s = weighted_sum(&[8, 7, 6, 5, 4, 3, 2], &number)?;
    ensure(is_digit_of(number.last_char()?, (-s).rem_euclid(11) % 10))
}
