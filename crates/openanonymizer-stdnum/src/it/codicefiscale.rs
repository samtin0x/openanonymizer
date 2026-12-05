// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.it.codicefiscale`: the Italian fiscal code (codice fiscale).

use super::iva;
use crate::prelude::*;

const ODD: [i64; 26] = [1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18, 20, 11, 3, 6, 8, 12, 14, 16, 10, 22, 25, 24, 23];

fn date_digit(c: char) -> Result<i64> {
    if c.is_ascii_digit() {
        return Ok(c as i64 - '0' as i64);
    }
    index_in("LMNPQRSTUV", c)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, " -:")));
    if number.len() == 11 {
        return iva::validate(&number);
    }
    ensure(number.len() == 16)?;
    let n = &number;
    let dl = |c: char| c.is_ascii_digit() || "LMNPQRSTUV".contains(c);
    let ok = n[..6].iter().all(char::is_ascii_uppercase)
        && dl(n[6])
        && dl(n[7])
        && "ABCDEHLMPRST".contains(n[8])
        && dl(n[9])
        && dl(n[10])
        && n[11].is_ascii_uppercase()
        && dl(n[12])
        && dl(n[13])
        && dl(n[14])
        && n[15].is_ascii_uppercase();
    ensure(ok)?;
    let val = |c: char, odd: bool| -> i64 {
        let byte = u8::try_from(c).expect("the layout check admits ASCII digits and capitals only");
        let k = byte - if c.is_ascii_digit() { b'0' } else { b'A' };
        if odd {
            ODD[usize::from(k)]
        } else {
            i64::from(k)
        }
    };
    let mut code = 0;
    for (i, &c) in n[..15].iter().enumerate() {
        code += val(c, i % 2 == 0);
    }
    ensure(n[15] == alphabet_char("ABCDEFGHIJKLMNOPQRSTUVWXYZ", code % 26))?;
    let day = (date_digit(n[9])? * 10 + date_digit(n[10])?) % 40;
    let month = index_in("ABCDEHLMPRST", n[8])? + 1;
    let mut year = date_digit(n[6])? * 10 + date_digit(n[7])? + 1900;
    if year < 1920 {
        year += 100;
    }
    calendar_date(year, month, day).map(|_| ())
}
