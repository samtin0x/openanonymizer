// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.in_.vid`: the Indian Aadhaar virtual ID (VID).

use crate::checksum::verhoeff;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 16)?;
    ensure(matches!(number[0], '2'..='9') && number[1..].iter().all(char::is_ascii_digit))?;
    let rev: Vec<char> = number.iter().rev().copied().collect();
    ensure(number != rev)?;
    verhoeff::validate(&number)
}
