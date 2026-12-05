// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.fi.hetu`: the Finnish personal identity code (HETU).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "")));
    // ^(?P<day>[0123]\d)(?P<month>[01]\d)(?P<year>\d\d)(?P<century>[-+ABCDEFYXWVU])(?P<individual>\d\d\d)
    //   (?P<control>[0-9ABCDEFHJKLMNPRSTUVWXY])$       (\d: any Unicode decimal digit)
    ensure(ends_at(&number, 11))?;
    let n = &number;
    let d = |i: usize| is_decimal(n[i]);
    let ok = "0123".contains(n[0])
        && d(1)
        && "01".contains(n[2])
        && d(3)
        && d(4)
        && d(5)
        && "-+ABCDEFYXWVU".contains(n[6])
        && d(7)
        && d(8)
        && d(9)
        && "0123456789ABCDEFHJKLMNPRSTUVWXY".contains(n[10]);
    ensure(ok)?;
    let day = n[0..2].parse_i64()?;
    let month = n[2..4].parse_i64()?;
    let year = n[4..6].parse_i64()?;
    let century = match n[6] {
        '+' => 1800,
        'A'..='F' => 2000,
        _ => 1900,
    };
    let individual = n[7..10].parse_i64()?;
    ensure_component(is_calendar_date(century + year, month, day))?;
    ensure_component(individual >= 2)?;
    ensure_component(!(900..=999).contains(&individual))?;
    // the number DDMMYYNNN
    let checkable = ((day * 100 + month) * 100 + year) * 1000 + individual;
    let c = alphabet_char("0123456789ABCDEFHJKLMNPRSTUVWXY", checkable % 31);
    ensure(n[10] == c)
}
