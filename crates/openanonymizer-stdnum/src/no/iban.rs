// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.no.iban`: the Norwegian part of an IBAN: the embedded account number.

use super::kontonr;
use crate::iban;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = iban::validate(v, false)?;
    let c = iban::compact(&number);
    ensure_component(c.starts_with_str("NO"))?;
    kontonr::validate(c.after(4))
}
