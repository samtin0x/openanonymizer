// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.iso7064.mod_97_10`: the ISO 7064 MOD 97-10 checksum (IBANs and other bank numbers).

use crate::prelude::*;

/// `stdnum.iso7064.mod_97_10.checksum`: every character becomes its base-36 value, written in decimal, and the
/// concatenation of those numbers is taken modulo 97.
pub(crate) fn mod_97_10_checksum(v: &[char]) -> Result<i64> {
    if v.is_empty() {
        return Err(Invalid::Malformed); // no number to read
    }
    let mut m: i64 = 0;
    for &c in v {
        // one base-36 digit: white space fails, as any other character that is not a letter or a digit
        let d = i64::from(digit_in_radix(c, 36).ok_or(Invalid::Malformed)?);
        if d >= 10 {
            m = (m * 100 + d) % 97;
        } else {
            m = (m * 10 + d) % 97;
        }
    }
    Ok(m)
}
