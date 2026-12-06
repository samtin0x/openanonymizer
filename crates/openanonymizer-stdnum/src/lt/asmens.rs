// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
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
