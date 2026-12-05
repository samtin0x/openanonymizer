// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.lt.asmens`: the Lithuanian personal code (asmens kodas).

use crate::ee::ik;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    if number[0] != '9' {
        ik::birth_date(&number)?;
    }
    ensure(is_digit_of(number[10], ik::calc_check_digit(&number)?))
}
