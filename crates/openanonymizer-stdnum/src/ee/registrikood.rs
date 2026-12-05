// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ee.registrikood`: the Estonian organisation registration code (registrikood).

use super::ik;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 8)?;
    ensure_component("1789".contains(number[0]))?;
    ensure(is_digit_of(number[7], ik::calc_check_digit(&number)?))
}
