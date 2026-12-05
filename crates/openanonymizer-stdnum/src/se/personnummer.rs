// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.se.personnummer`: the Swedish personal identity number (personnummer).

use crate::checksum::luhn;
use crate::prelude::*;
use crate::Date;

fn compact(v: &[char]) -> Vec<char> {
    let mut number = clean(v, " :");
    let n = number.len();
    if (n == 10 || n == 12) && !"-+".contains(number[n - 5]) {
        let mut x = number[..n - 4].to_vec();
        x.push('-');
        x.extend_from_slice(&number[n - 4..]);
        number = x;
    }
    let head: Vec<char> = number.drop_last(5).iter().copied().filter(|&c| c != '-' && c != '+').collect();
    let mut out = head;
    out.extend(number.tail(5));
    out
}

fn birth_date(v: &[char], today: Date) -> Result<Date> {
    let number = compact(v);
    let (year, month, day);
    if number.len() == 13 {
        year = number.head(4).parse_i64()?;
        month = number.span(4, 6).parse_i64()?;
        day = number.span(6, 8).parse_i64()?;
    } else {
        let ty = i64::from(today.0);
        let mut century = ty.div_euclid(100);
        let yy = number.head(2).parse_i64()?;
        if yy > ty.rem_euclid(100) {
            century -= 1;
        }
        if number.nth_last(4)? == '+' {
            century -= 1;
        }
        // the year: the century's digits, then the number's first two
        let mut s = to_chars(&century.to_string());
        s.extend(number.head(2));
        year = s.parse_i64()?;
        month = number.span(2, 4).parse_i64()?;
        day = number.span(4, 6).parse_i64()?;
    }
    calendar_date(year, month, day)
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = compact(v);
    ensure(number.len() == 11 || number.len() == 13)?;
    let digits = [number.drop_last(5), number.tail(4)].concat();
    if !"-+".contains(number.nth_last(4)?) || !is_digits(&digits) {
        return Err(Invalid::Number);
    }
    birth_date(&number, today)?;
    luhn::validate(digits.tail(10)).map(|_| ())
}
