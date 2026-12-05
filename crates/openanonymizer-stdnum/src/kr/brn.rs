// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.kr.brn`: the South Korean business registration number (BRN).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 10)?;
    ensure(is_digits(&number))?;
    let bad = number[..3].text().as_str() < "101" || number[3..5].is("00") || number[5..9].is("0000");
    ensure_component(!bad)
}
