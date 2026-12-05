// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.gr.amka`: the Greek social security number (AMKA).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 11)?;
    luhn::validate(&number)?;
    let day = number.head(2).parse_i64()?;
    let month = number.span(2, 4).parse_i64()?;
    let year = number.span(4, 6).parse_i64()? + 1900;
    if is_calendar_date(year, month, day) || is_calendar_date(year + 100, month, day) {
        Ok(())
    } else {
        Err(Invalid::Component)
    }
}
