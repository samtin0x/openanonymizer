// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.fr.nir`: the French social security number (NIR).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, " .")));
    if !is_digits(number.head(5)) || !is_digits(number.after(7)) {
        return Err(Invalid::Number);
    }
    let dept = number.span(5, 7);
    if !is_digits(dept) && !dept.is("2A") && !dept.is("2B") {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 15)?;
    let mut n = number.clone();
    if dept.is("2A") {
        n[5] = '1';
        n[6] = '9';
    } else if dept.is("2B") {
        n[5] = '1';
        n[6] = '8';
    }
    let check = 97 - parse_integer(n.head(13))?.rem_euclid(97);
    ensure(number.after(13).is(&format!("{check:02}")))
}
