// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.at.businessid`: the Austrian company register number (Firmenbuchnummer).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&clean(v, " -./"));
    if to_upper(&number).starts_with_str("FN") {
        number = number.after(2).to_vec();
    }
    // `^[0-9]+[a-z]$` (the number is stripped, so no final newline is left for `$`)
    let ok = match number.split_last() {
        Some((last, digits)) => {
            last.is_ascii_lowercase() && !digits.is_empty() && digits.iter().all(char::is_ascii_digit)
        }
        None => false,
    };
    ensure(ok)
}
