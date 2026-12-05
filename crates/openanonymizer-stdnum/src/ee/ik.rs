// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ee.ik`: the Estonian personal code (isikukood).

use crate::prelude::*;
use crate::Date;

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = trim(&clean(v, " "));
    let c0 = number.char_at(0)?;
    let century = match c0 {
        '1' | '2' => 1800,
        '3' | '4' => 1900,
        '5' | '6' => 2000,
        '7' | '8' => 2100,
        _ => return Err(Invalid::Component),
    };
    let year = century + number.span(1, 3).parse_i64()?;
    let month = number.span(3, 5).parse_i64()?;
    let day = number.span(5, 7).parse_i64()?;
    calendar_date(year, month, day)
}

pub(crate) fn calc_check_digit(number: &[char]) -> Result<i64> {
    let body = number.drop_last(1);
    let mut check = 0;
    for (i, &c) in (0i64..).zip(body.iter()) {
        check += (i % 9 + 1) * digit_value(c)?;
    }
    check %= 11;
    if check == 10 {
        check = 0;
        for (i, &c) in (0i64..).zip(body.iter()) {
            check += ((i + 2) % 9 + 1) * digit_value(c)?;
        }
        check %= 11;
    }
    Ok(check % 10)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    birth_date(&number)?;
    ensure(is_digit_of(number.last_char()?, calc_check_digit(&number)?))
}
