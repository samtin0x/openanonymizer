// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.sk.dph`: the Slovak VAT number (IČ DPH).

use crate::cz::rc;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("SK") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    if rc::validate(&number).is_ok() {
        return Ok(());
    }
    if number[0] == '0' || ![2, 3, 4, 7, 8, 9].contains(&digit_value(number[2])?) {
        return Err(Invalid::Number);
    }
    ensure(parse_integer(&number)? % 11 == 0)
}
