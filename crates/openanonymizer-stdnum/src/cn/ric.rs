// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.cn.ric`: the Chinese resident identity card number (RIC).

use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "")));
    ensure(number.len() == 18)?;
    ensure(is_digits(number.drop_last(1)))?;
    let n13 = parse_integer_radix(number.drop_last(1), 13)?;
    let ck = (1 - 2 * n13).rem_euclid(11);
    let ck = i64::try_from(ck).map_err(|_| Invalid::Malformed)?;
    let ok = if ck == 10 { number.last_char()? == 'X' } else { is_digit_of(number.last_char()?, ck) };
    ensure(ok)?;
    let year = number.span(6, 10).parse_i64()?;
    let month = number.span(10, 12).parse_i64()?;
    let day = number.span(12, 14).parse_i64()?;
    calendar_date(year, month, day)?;
    let code = u32::try_from(parse_integer(number.head(6))?).map_err(|_| Invalid::Malformed)?;
    let i = tables::CN_LOC.binary_search_by(|(c, _)| c.cmp(&code)).map_err(|_| Invalid::Component)?;
    for &(kind, lo, hi) in tables::CN_LOC[i].1 {
        if kind == 0 {
            return Ok(());
        }
        if i64::from(lo) <= year && year <= i64::from(hi) {
            return Ok(());
        }
    }
    Err(Invalid::Component)
}
