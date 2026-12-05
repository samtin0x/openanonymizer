// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.at.uid`: the Austrian VAT number (Umsatzsteuer-Identifikationsnummer, UID).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -./")));
    if number.starts_with_str("AT") {
        number = number.after(2).to_vec();
    }
    if !number.starts_with_str("U") || !is_digits(&number[1..]) {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 9)?;
    let check = (6 - luhn::checksum(&number[1..8])?).rem_euclid(10);
    ensure(is_digit_of(number[8], check))
}
