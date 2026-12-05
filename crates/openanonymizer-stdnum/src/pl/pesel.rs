// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pl.pesel`: the Polish national identification number (PESEL).

use crate::prelude::*;
use crate::Date;

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = trim(&to_upper(&clean(v, " -")));
    let mut year = number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let day = number.span(4, 6).parse_i64()?;
    year += match month / 20 {
        0 => 1900,
        1 => 2000,
        2 => 2100,
        3 => 2200,
        4 => 1800,
        _ => return Err(Invalid::Malformed),
    };
    calendar_date(year, month % 20, day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    let check = weighted_sum(&[1, 3, 7, 9, 1, 3, 7, 9, 1, 3], &number[..10])?;
    ensure(is_digit_of(number[10], (10 - check).rem_euclid(10)))?;
    birth_date(&number).map(|_| ())
}
