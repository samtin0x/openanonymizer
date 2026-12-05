// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.me.iban`: the Montenegrin part of an IBAN: the national check digits.

use crate::iban;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = iban::validate(v, false)?;
    ensure_component(number.starts_with_str("ME"))?;
    ensure(parse_integer(number.after(4))? % 97 == 1)
}
