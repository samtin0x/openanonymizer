// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ee.kmkr`: the Estonian VAT number (KMKR).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " ")));
    if number.starts_with_str("EE") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 9)?;
    ensure(weighted_sum(&[3, 7, 1, 3, 7, 1, 3, 7, 1], &number)? % 10 == 0)
}
