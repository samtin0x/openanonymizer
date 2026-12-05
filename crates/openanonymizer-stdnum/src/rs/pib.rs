// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.rs.pib`: the Serbian tax number (PIB).

use crate::checksum::mod11;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(is_digits(&number))?;
    ensure(number.len() == 9)?;
    mod11::mod_11_10(&number)
}
