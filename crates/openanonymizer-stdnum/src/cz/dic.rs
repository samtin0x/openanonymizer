// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.cz.dic`: the Czech VAT number (DIČ).

use super::rc;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " /")));
    if number.starts_with_str("CZ") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    let n = number.len();
    if n == 8 {
        ensure_component(!number.starts_with_str("9"))?;
        let mut s = 0;
        for (i, &c) in (0i64..).zip(number[..7].iter()) {
            s += (8 - i) * digit_value(c)?;
        }
        let check = (11 - s).rem_euclid(11);
        let check = if check == 0 { 1 } else { check } % 10;
        ensure(is_digit_of(number[7], check))
    } else if n == 9 && number.starts_with_str("6") {
        let mut s = 0;
        for (i, &c) in (0i64..).zip(number[1..8].iter()) {
            s += (8 - i) * digit_value(c)?;
        }
        let check = s % 11;
        ensure(is_digit_of(number[8], (8 - (10 - check).rem_euclid(11)).rem_euclid(10)))
    } else if n == 9 || n == 10 {
        rc::validate(&number)
    } else {
        Err(Invalid::Number)
    }
}
