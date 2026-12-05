// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.do.rnc`: the Dominican Republic taxpayer number (RNC).

use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    if tables::DO_RNC_WHITELIST.binary_search(&number.text().as_str()).is_ok() {
        return Ok(());
    }
    ensure(number.len() == 9)?;
    let check = weighted_sum(&[7, 9, 8, 6, 5, 4, 3, 2], &number)? % 11;
    ensure(is_digit_of(number[8], (10 - check).rem_euclid(9) + 1))
}
