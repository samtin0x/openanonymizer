// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ua.rntrc`: the Ukrainian taxpayer number (RNOKPP).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 10)?;
    ensure(is_digits(&number))?;
    let t = weighted_sum(&[-1, 5, 7, 9, 4, 6, 10, 5, 7], &number)?;
    ensure(is_digit_of(number[9], t.rem_euclid(11) % 10))
}
