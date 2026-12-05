// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.lv.pvn`: the Latvian VAT and personal code (PVN / personas kods).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("LV") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    let pers = |n: &[char]| -> Result<i64> { Ok((1 + weighted_sum(&[10, 5, 8, 4, 2, 1, 6, 3, 7, 9], n)?) % 11 % 10) };
    if number[0] > '3' {
        ensure(weighted_sum(&[9, 1, 4, 8, 3, 10, 2, 5, 7, 6, 1], &number)? % 11 == 3)
    } else if number.starts_with_str("32") {
        ensure(is_digit_of(number[10], pers(&number[..10])?))
    } else {
        let day = number.head(2).parse_i64()?;
        let month = number.span(2, 4).parse_i64()?;
        let year = number.span(4, 6).parse_i64()? + 1800 + digit_value(number[6])? * 100;
        calendar_date(year, month, day)?;
        ensure(is_digit_of(number[10], pers(&number[..10])?))
    }
}
