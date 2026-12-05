// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.iso7064.mod_11_10`: the ISO 7064 MOD 11,10 check digit.

use crate::prelude::*;

/// `stdnum.iso7064.mod_11_10.validate`
pub(crate) fn mod_11_10(v: &[char]) -> Result<()> {
    let mut check = 5i64;
    for &c in v {
        let d = digit_value(c).map_err(|_| Invalid::Number)?;
        check = ((if check == 0 { 10 } else { check }) * 2 % 11 + d) % 10;
    }
    ensure(check == 1)
}
