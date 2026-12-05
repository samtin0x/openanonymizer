// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ec.ci`: the Ecuadorian personal identity number (CI).

use crate::prelude::*;

pub(crate) fn province_ok(n: &[char]) -> bool {
    let p = n[..2].text();
    !((p.as_str() < "01" || p.as_str() > "24") && p != "30" && p != "50")
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() == 10)?;
    ensure(is_digits(&number))?;
    ensure_component(province_ok(&number))?;
    ensure_component(number[2] <= '6')?;
    let mut s = 0;
    for (i, &c) in number.iter().enumerate() {
        let x = [2, 1][i % 2] * digit_value(c)?;
        s += if x > 9 { x - 9 } else { x };
    }
    ensure(s % 10 == 0)
}
