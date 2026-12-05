// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.kr.rrn`: the South Korean resident registration number (RRN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "-"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 13)?;
    let mut year = number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let day = number.span(4, 6).parse_i64()?;
    year += if "1256".contains(number[6]) {
        1900
    } else if "3478".contains(number[6]) {
        2000
    } else {
        1800
    };
    calendar_date(year, month, day)?;
    ensure_component(number.span(7, 9).parse_i64()? <= 96)?;
    let check = weighted_sum(&[2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5], &number[..12])?;
    ensure(is_digit_of(number[12], (11 - check % 11) % 10))
}
