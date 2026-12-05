// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.ccc`: the Spanish bank account number (Código Cuenta Cliente).

use crate::prelude::*;

fn calc_check_digit(v: &[char]) -> Result<String> {
    let mut check: i64 = 0;
    for (i, &c) in v.iter().enumerate() {
        check += digit_value(c)? * (1i64 << i);
    }
    let check = check % 11;
    Ok((if check < 2 { check } else { 11 - check }).to_string())
}

/// stdnum.es.ccc.validate
pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, " -")));
    ensure(number.len() == 20)?;
    ensure(is_digits(&number))?;
    let mut a = to_chars("00");
    a.extend(number.head(8));
    let calc = calc_check_digit(&a)? + &calc_check_digit(number.after(10))?;
    ensure(number.span(8, 10).is(&calc))
}
