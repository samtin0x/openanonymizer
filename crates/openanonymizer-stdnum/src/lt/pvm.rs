// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.lt.pvm`: the Lithuanian VAT number (PVM mokėtojo kodas).

use crate::prelude::*;

fn check_digit(body: &[char]) -> Result<i64> {
    let mut check = 0;
    for (i, &c) in (0i64..).zip(body.iter()) {
        check += (1 + i % 9) * digit_value(c)?;
    }
    check %= 11;
    if check == 10 {
        check = 0;
        for (i, &c) in (0i64..).zip(body.iter()) {
            check += (1 + (i + 2) % 9) * digit_value(c)?;
        }
    }
    Ok(check % 11 % 10)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("LT") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    match number.len() {
        9 => ensure_component(number[7] == '1')?,
        12 => ensure_component(number[10] == '1')?,
        _ => return Err(Invalid::Number),
    }
    ensure(is_digit_of(number[number.len() - 1], check_digit(number.drop_last(1))?))
}
