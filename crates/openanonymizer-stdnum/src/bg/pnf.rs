// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.bg.pnf`: the Bulgarian foreigner's personal number (PNF / `LNCh`).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -.")));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    let s = weighted_sum(&[21, 19, 17, 13, 11, 9, 7, 3, 1], number.drop_last(1))? % 10;
    ensure(is_digit_of(number.last_char()?, s))
}
