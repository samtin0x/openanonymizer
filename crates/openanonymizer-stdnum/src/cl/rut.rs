// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.cl.rut`: the Chilean national tax number (RUT).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("CL") {
        number = number.after(2).to_vec();
    }
    ensure(number.len() == 8 || number.len() == 9)?;
    let body = number.drop_last(1);
    ensure(is_digits(body))?;
    let mut s = 0;
    for (i, &c) in (0i64..).zip(body.iter().rev()) {
        s += digit_value(c)? * (4 + (5 - i).rem_euclid(6));
    }
    let c = alphabet_char("0123456789K", s % 11);
    ensure(number.last_char()? == c)
}
