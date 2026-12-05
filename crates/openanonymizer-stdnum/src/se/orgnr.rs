// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.se.orgnr`: the Swedish organisation number (organisationsnummer).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    luhn::validate(&number).map(|_| ())
}
