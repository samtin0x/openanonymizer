// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.gb.nhs`: the NHS number of England, Wales and the Isle of Man.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    let mut s = 0;
    for (i, &c) in (0i64..).zip(number.iter().rev()) {
        s += (i + 1) * digit_value(c)?;
    }
    ensure(s % 11 == 0)
}
