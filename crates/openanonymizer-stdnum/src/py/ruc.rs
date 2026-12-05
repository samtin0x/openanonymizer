// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.py.ruc`: the Paraguayan taxpayer number (RUC).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() <= 9)?;
    ensure(is_digits(&number))?;
    let body = number.drop_last(1);
    let mut s = 0;
    for (i, &c) in (0i64..).zip(body.iter().rev()) {
        s += (i + 2) * digit_value(c)?;
    }
    ensure(is_digit_of(number.last_char()?, (-s).rem_euclid(11) % 10))
}
