// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.bg.vat`: the Bulgarian VAT and company number (EIK / BULSTAT).

use super::egn;
use super::pnf;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("BG") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    if number.len() == 9 {
        let body = &number[..8];
        let mut check = 0;
        for (i, &c) in (0i64..).zip(body.iter()) {
            check += (i + 1) * digit_value(c)?;
        }
        check %= 11;
        if check == 10 {
            check = 0;
            for (i, &c) in (0i64..).zip(body.iter()) {
                check += (i + 3) * digit_value(c)?;
            }
            check %= 11;
        }
        ensure(is_digit_of(number[8], check % 10))
    } else if number.len() == 10 {
        let egn = egn::validate(&number).is_ok();
        let pnf = pnf::validate(&number).is_ok();
        let other = (11 - weighted_sum(&[4, 3, 2, 7, 6, 5, 4, 3, 2], &number[..9])?).rem_euclid(11);
        ensure(egn || pnf || is_digit_of(number[9], other))
    } else {
        Err(Invalid::Number)
    }
}
