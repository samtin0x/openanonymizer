// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ca.bc_phn`: the British Columbia personal health number (PHN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "- "));
    ensure(number.len() == 10)?;
    ensure(is_digits(&number))?;
    ensure_component(number[0] == '9')?;
    let w = [2, 4, 8, 5, 10, 9, 7, 3];
    let mut s = 0;
    for (w, &c) in w.iter().zip(number[1..9].iter()) {
        s += w * digit_value(c)? % 11;
    }
    ensure(is_digit_of(number[9], (11 - s).rem_euclid(11)))
}
