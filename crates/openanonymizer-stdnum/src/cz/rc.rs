// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.cz.rc`: the Czech and Slovak birth number (rodné číslo).

use crate::prelude::*;
use crate::Date;

fn birth_date(number: &[char]) -> Result<Date> {
    let mut year = 1900 + number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()? % 50 % 20;
    let day = number.span(4, 6).parse_i64()?;
    if number.len() == 9 {
        if year >= 1980 {
            year -= 100;
        }
        if year > 1953 {
            return Err(Invalid::Number);
        }
    } else if year < 1954 {
        year += 100;
    }
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " /")));
    ensure(is_digits(&number))?;
    ensure(number.len() == 9 || number.len() == 10)?;
    birth_date(&number)?;
    if number.len() == 10 {
        let check = parse_integer(number.drop_last(1))? % 11 % 10;
        ensure(is_digit_of(number.last_char()?, check as i64))?;
    }
    Ok(())
}
