// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.my.nric`: the Malaysian national registration identity card number (NRIC / MyKad).

use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -*"));
    ensure(number.len() == 12)?;
    ensure(is_digits(&number))?;
    let year = number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let day = number.span(4, 6).parse_i64()?;
    ensure_component(is_calendar_date(year + 1900, month, day) || is_calendar_date(year + 2000, month, day))?;
    ensure_component(tables::MY_BP.binary_search(&number[6..8].text().as_str()).is_ok())
}
