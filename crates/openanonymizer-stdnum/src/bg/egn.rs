// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.bg.egn`: the Bulgarian personal identity number (EGN).

use crate::prelude::*;
use crate::Date;

fn birth_date(number: &[char]) -> Result<Date> {
    let mut year = number.head(2).parse_i64()? + 1900;
    let mut month = number.span(2, 4).parse_i64()?;
    let day = number.span(4, 6).parse_i64()?;
    if month > 40 {
        year += 100;
        month -= 40;
    } else if month > 20 {
        year -= 100;
        month -= 20;
    }
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -.")));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    birth_date(&number)?;
    let s = weighted_sum(&[2, 4, 8, 5, 10, 9, 7, 3, 6], number.drop_last(1))? % 11 % 10;
    ensure(is_digit_of(number.last_char()?, s))
}
