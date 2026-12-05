// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pt.nif`: the Portuguese tax number (NIF).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("PT") {
        number = number.after(2).to_vec();
    }
    if !is_digits(&number) || number[0] == '0' {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 9)?;
    let mut s = 0;
    for (i, &c) in (0i64..).zip(number[..8].iter()) {
        s += (9 - i) * digit_value(c)?;
    }
    ensure(is_digit_of(number[8], (11 - s).rem_euclid(11) % 10))
}
