// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.no.kontonr`: the Norwegian bank account number.

use crate::checksum::luhn;
use crate::prelude::*;

/// stdnum.no.kontonr.validate
pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&clean(v, " .-"));
    if number.starts_with_str("0000") {
        number = number.after(4).to_vec();
    }
    ensure(is_digits(&number))?;
    if number.len() == 7 {
        luhn::validate(&number)?;
    } else if number.len() == 11 {
        let s = weighted_sum(&[6, 7, 8, 9, 4, 5, 6, 7, 8, 9], &number)? % 11;
        ensure(is_digit_of(number.last_char()?, s))?;
    } else {
        return Err(Invalid::Number);
    }
    Ok(())
}
