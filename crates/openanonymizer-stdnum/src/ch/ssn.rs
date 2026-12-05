// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ch.ssn`: the Swiss social security number (AHV / AVS).

use crate::checksum::ean;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " ."));
    ensure(number.len() == 13)?;
    ensure_component(number.starts_with_str("756"))?;
    ean::validate(&number).map(|_| ())
}
