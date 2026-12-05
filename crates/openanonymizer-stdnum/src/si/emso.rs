// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.si.emso`: the Slovenian (and Yugoslav) unique master citizen number (EMŠO / JMBG).

use crate::prelude::*;
use crate::Date;

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = trim(&clean(v, " "));
    let day = number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let mut year = number.span(4, 7).parse_i64()?;
    year += if year < 800 { 2000 } else { 1000 };
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 13)?;
    ensure(is_digits(&number))?;
    birth_date(&number)?;
    let total = weighted_sum(&[7, 6, 5, 4, 3, 2, 7, 6, 5, 4, 3, 2], &number)?;
    ensure(is_digit_of(number[12], (-total).rem_euclid(11) % 10))
}
