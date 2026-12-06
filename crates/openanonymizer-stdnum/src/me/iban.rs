// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.me.iban`: the Montenegrin part of an IBAN: the national check digits.

use crate::iban;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = iban::validate(v, false)?;
    ensure_component(number.starts_with_str("ME"))?;
    ensure(parse_integer(number.after(4))? % 97 == 1)
}
