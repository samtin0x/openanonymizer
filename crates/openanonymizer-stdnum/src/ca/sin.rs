// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ca.sin`: the Canadian social insurance number (SIN).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "- "));
    ensure(number.len() == 9)?;
    ensure(is_digits(&number))?;
    ensure_component(!"08".contains(number[0]))?;
    luhn::validate(&number).map(|_| ())
}
