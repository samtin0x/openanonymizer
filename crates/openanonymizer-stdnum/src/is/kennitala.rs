// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.is.kennitala`: the Icelandic personal and organisation number (kennitala).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "-")));
    // ^(?P<day>[01234567]\d)(?P<month>[01]\d)(?P<year>\d\d)(?P<random>\d\d)(?P<control>\d)(?P<century>[09])$
    let n = &number;
    let ok = (n.len() == 10)
        && "01234567".contains(n[0])
        && is_decimal(n[1])
        && "01".contains(n[2])
        && n[3..9].iter().all(|&c| is_decimal(c))
        && "09".contains(n[9]);
    ensure(ok)?;
    let day = n[0..2].parse_i64()?;
    let month = n[2..4].parse_i64()?;
    let year = n[4..6].parse_i64()? + if n[9] == '9' { 1900 } else { 2000 };
    ensure_component(is_calendar_date(year, month, if day >= 40 { day - 40 } else { day }))?;
    ensure(weighted_sum(&[3, 2, 7, 6, 5, 4, 3, 2, 1, 0], n)? % 11 == 0)
}
