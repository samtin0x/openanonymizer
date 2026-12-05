// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.fr.siret`: the French establishment identifier (SIRET).

use super::siren;
use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " ."));
    ensure(is_digits(&number))?;
    ensure(number.len() == 14)?;
    if number.starts_with_str("356000000") && !number.is("35600000000048") {
        let mut s = 0;
        for &c in &number {
            s += digit_value(c)?;
        }
        ensure(s % 5 == 0)?;
    } else {
        luhn::validate(&number)?;
    }
    siren::validate(number.head(9))
}
