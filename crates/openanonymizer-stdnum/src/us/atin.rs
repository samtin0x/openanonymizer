// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.us.atin`: the US adoption taxpayer identification number (ATIN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let n = trim(&clean(v, ""));
    // ^[0-9]{3}-?[0-9]{2}-?[0-9]{4}$
    let mut i = 0;
    let dg = |i: &mut usize, k: usize| -> bool {
        for _ in 0..k {
            if *i < n.len() && n[*i].is_ascii_digit() {
                *i += 1;
            } else {
                return false;
            }
        }
        true
    };
    let mut ok = dg(&mut i, 3);
    if ok && i < n.len() && n[i] == '-' {
        i += 1;
    }
    ok = ok && dg(&mut i, 2);
    if ok && i < n.len() && n[i] == '-' {
        i += 1;
    }
    ok = ok && dg(&mut i, 4) && ends_at(&n, i);
    ensure(ok)?;
    ensure(!trim(&clean(v, "-")).is_empty())
}
