// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.fr.siren`: the French company identifier (SIREN).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " ."));
    ensure(is_digits(&number))?;
    ensure(number.len() == 9)?;
    luhn::validate(&number).map(|_| ())
}
