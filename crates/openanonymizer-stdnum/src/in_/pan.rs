// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.in_.pan`: the Indian permanent account number (PAN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() == 10)?;
    let ok = number[..5].iter().all(char::is_ascii_uppercase)
        && number[5..9].iter().all(char::is_ascii_digit)
        && number[9].is_ascii_uppercase();
    ensure(ok)?;
    ensure_component("ABCFGHLJPTK".contains(number[3]))?;
    ensure_component(!number[5..9].is("0000"))
}
