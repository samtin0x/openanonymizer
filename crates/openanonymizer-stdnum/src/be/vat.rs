// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.be.vat`: the Belgian enterprise number (ondernemingsnummer), also the VAT number.

use crate::prelude::*;

fn compact(v: &[char]) -> Vec<char> {
    let mut number = trim(&to_upper(&clean(v, " -./")));
    if number.starts_with_str("BE") {
        number = number.after(2).to_vec();
    }
    if number.starts_with_str("(0)") {
        number = [&['0'][..], &number[3..]].concat();
    }
    if number.len() == 9 {
        number.insert(0, '0');
    }
    number
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 10)?;
    ensure_component("01".contains(number[0]))?;
    ensure((number.drop_last(2).parse_i64()? + number.tail(2).parse_i64()?) % 97 == 0)
}
