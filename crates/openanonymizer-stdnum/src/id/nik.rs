// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.id.nik`: the Indonesian population identity number (NIK).

use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(is_digits(&number))?;
    ensure(number.len() == 16)?;
    let day = number.span(6, 8).parse_i64()? % 40;
    let month = number.span(8, 10).parse_i64()?;
    let year = number.span(10, 12).parse_i64()?;
    ensure_component(is_calendar_date(year + 1900, month, day) || is_calendar_date(year + 2000, month, day))?;
    ensure_component(tables::ID_LOC.binary_search(&number[..4].text().as_str()).is_ok())
}
