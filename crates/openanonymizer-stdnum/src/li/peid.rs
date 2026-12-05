// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.li.peid`: the Liechtenstein personal identifier (PEID).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim_start_char(&trim(&clean(v, " .")), '0');
    ensure((4..=12).contains(&number.len()))?;
    ensure(is_digits(&number))
}
