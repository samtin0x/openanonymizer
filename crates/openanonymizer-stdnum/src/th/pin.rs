// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.th.pin`: the Thai personal identification number.

use crate::prelude::*;

/// `stdnum.th.pin.calc_check_digit` (of the first twelve digits)
pub(crate) fn check_digit(number: &[char]) -> Result<i64> {
    let mut s = 0;
    for (i, &c) in (0i64..).zip(number.head(12).iter()) {
        s += (2 - i) * digit_value(c)?;
    }
    Ok((1 - s.rem_euclid(11)).rem_euclid(10))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 13)?;
    ensure(is_digits(&number))?;
    ensure_component(!"09".contains(number[0]))?;
    ensure(is_digit_of(number[12], check_digit(&number)?))
}
