// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.mx.rfc`: the Mexican tax number (RFC), with its check digit.

use crate::prelude::*;

const BLACKLIST: &[&str] = &[
    "BUEI", "BUEY", "CACA", "CACO", "CAGA", "CAGO", "CAKA", "CAKO", "COGE", "COJA", "COJE", "COJI", "COJO", "CULO",
    "FETO", "GUEY", "JOTO", "KACA", "KACO", "KAGA", "KAGO", "KAKA", "KOGE", "KOJO", "KULO", "MAME", "MAMO", "MEAR",
    "MEAS", "MEON", "MION", "MOCO", "MULA", "PEDA", "PEDO", "PENE", "PUTA", "PUTO", "QULO", "RATA", "RUIN",
];

fn validate_date(v: &[char]) -> Result<()> {
    let year = v.head(2).parse_i64()?;
    let month = v.span(2, 4).parse_i64()?;
    let day = v.span(4, 6).parse_i64()?;
    calendar_date(year + 2000, month, day).map(|_| ())
}

/// stdnum.mx.rfc.validate(number, `validate_check_digits=True`)
const ALPHA: &str = "0123456789ABCDEFGHIJKLMN&OPQRSTUVWXYZ Ñ";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "-_ ")));
    let letter = |c: char| c.is_ascii_uppercase() || c == '&' || c == 'Ñ';
    let n = number.len();
    if n == 10 || n == 13 {
        let ok = number[..4].iter().all(|&c| letter(c))
            && number[4..10].iter().all(char::is_ascii_digit)
            && number[10..].iter().all(|&c| c.is_ascii_digit() || c.is_ascii_uppercase());
        ensure(ok)?;
        ensure_component(!BLACKLIST.contains(&number[..4].text().as_str()))?;
        validate_date(&number[4..10])?;
    } else if n == 12 {
        let ok = number[..3].iter().all(|&c| letter(c))
            && number[3..9].iter().all(char::is_ascii_digit)
            && number[9..].iter().all(|&c| c.is_ascii_digit() || c.is_ascii_uppercase());
        ensure(ok)?;
        validate_date(&number[3..9])?;
    } else {
        return Err(Invalid::Number);
    }
    if n >= 12 {
        let t = &number[n - 3..];
        let ok = (matches!(t[0], '1'..='9') || matches!(t[0], 'A'..='V'))
            && (matches!(t[1], '1'..='9') || t[1].is_ascii_uppercase())
            && (t[2].is_ascii_digit() || t[2] == 'A');
        ensure_component(ok)?;
        let mut body = to_chars("   ");
        body.extend_from_slice(&number[..n - 1]);
        let body = body.tail(12);
        let mut check = 0i64;
        for (i, &c) in (0i64..).zip(body.iter()) {
            check += index_in(ALPHA, c)? * (13 - i);
        }
        let c = alphabet_char(ALPHA, (11 - check).rem_euclid(11));
        ensure(number[n - 1] == c)?;
    }
    Ok(())
}
