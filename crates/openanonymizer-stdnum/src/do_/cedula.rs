// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.do.cedula`: the Dominican Republic national identity number (cédula).

use crate::checksum::luhn;
use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    if tables::DO_CEDULA_WHITELIST.binary_search(&number.text().as_str()).is_ok() {
        return Ok(());
    }
    ensure(number.len() == 11)?;
    luhn::validate(&number).map(|_| ())
}
