// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pe.ruc`: the Peruvian taxpayer number (RUC).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 11)?;
    ensure(is_digits(&number))?;
    ensure_component(["10", "15", "17", "20"].contains(&number[..2].text().as_str()))?;
    let c = (11 - weighted_sum(&[5, 4, 3, 2, 7, 6, 5, 4, 3, 2], &number)? % 11) % 10;
    ensure(is_digit_of(number[10], c))
}
