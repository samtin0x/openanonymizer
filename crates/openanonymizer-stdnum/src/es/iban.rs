// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.iban`: the Spanish part of an IBAN: the embedded CCC.

use super::ccc;
use crate::iban;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = iban::validate(v, false)?;
    let c = iban::compact(&number);
    ensure_component(c.starts_with_str("ES"))?;
    ccc::validate(c.after(4))
}
