// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ie.pps`: the Irish personal public service number (PPS).

use super::vat;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    // ^\d{7}[A-W][ABHWTX]?$
    let n = &number;
    let base = n.len() >= 8 && n[..7].iter().all(|&c| is_decimal(c)) && matches!(n[7], 'A'..='W');
    let rest_ok = if !base {
        false
    } else if n.len() == 8 {
        true
    } else if "ABHWTX".contains(n[8]) {
        ends_at(n, 9)
    } else {
        ends_at(n, 8)
    };
    ensure(rest_ok)?;
    if n.len() == 9 && "ABH".contains(n[8]) {
        let mut x = n[..7].to_vec();
        x.extend_from_slice(&n[8..]);
        ensure(n[7] == vat::calc_check_digit(&x)?)
    } else {
        ensure(n[7] == vat::calc_check_digit(&n[..7])?)
    }
}
