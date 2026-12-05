// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.il.idnr`: the Israeli identity number (Teudat Zehut).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = pad_zeros(&trim(&clean(v, " -")), 9);
    ensure(number.len() <= 9)?;
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    luhn::validate(&number).map(|_| ())
}
