// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ro.cnp`: the Romanian personal numerical code (CNP).

use crate::prelude::*;
use crate::Date;

pub(crate) fn birth_date(v: &[char]) -> Result<Date> {
    let number = trim(&clean(v, " -"));
    let c0 = number.char_at(0)?;
    let century = match c0 {
        '3' | '4' => 1800,
        '5' | '6' => 2000,
        _ => 1900,
    };
    let year = number.span(1, 3).parse_i64()? + century;
    let month = number.span(3, 5).parse_i64()?;
    let day = number.span(5, 7).parse_i64()?;
    calendar_date(year, month, day)
}

const COUNTIES: &[&str] = &[
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19",
    "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36", "37", "38",
    "39", "40", "41", "42", "43", "44", "45", "46", "47", "48", "51", "52", "70", "80", "81", "82", "83",
];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure_component("123456789".contains(number[0]))?;
    ensure(number.len() == 13)?;
    birth_date(&number)?;
    ensure_component(COUNTIES.contains(&number[7..9].text().as_str()))?;
    let check = weighted_sum(&[2, 7, 9, 1, 4, 6, 3, 5, 8, 2, 7, 9], &number[..12])? % 11;
    ensure(is_digit_of(number[12], if check == 10 { 1 } else { check }))
}
