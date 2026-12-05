// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.no.fodselsnummer`: the Norwegian birth number (fødselsnummer).

use crate::prelude::*;
use crate::Date;

fn birth_date(number: &[char]) -> Result<Date> {
    let mut day = number.head(2).parse_i64()?;
    let mut month = number.span(2, 4).parse_i64()?;
    let mut year = number.span(4, 6).parse_i64()?;
    let ind = number.span(6, 9).parse_i64()?;
    ensure_component(day < 80)?;
    if day > 40 {
        day -= 40;
    }
    if month > 40 {
        month -= 40;
    }
    if ind < 500 {
        year += 1900;
    } else if ind < 750 && year >= 54 {
        year += 1800;
    } else if ind < 1000 && year < 40 {
        year += 2000;
    } else if (900..1000).contains(&ind) && year >= 40 {
        year += 1900;
    } else {
        return Err(Invalid::Component);
    }
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = clean(v, " -:");
    ensure(number.len() == 11)?;
    ensure(is_digits(&number))?;
    let c1 = (11 - weighted_sum(&[3, 7, 6, 1, 8, 9, 4, 5, 2], &number)?).rem_euclid(11);
    ensure(is_digit_of(number[9], c1))?;
    let c2 = (11 - weighted_sum(&[5, 4, 3, 2, 7, 6, 5, 4, 3, 2], &number)?).rem_euclid(11);
    ensure(is_digit_of(number[10], c2))?;
    ensure_component(birth_date(&number)? <= today)
}
