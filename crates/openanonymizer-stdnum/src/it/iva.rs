// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.it.iva`: the Italian VAT number (partita IVA).

use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -:")));
    if number.starts_with_str("IT") {
        number = number.after(2).to_vec();
    }
    if !is_digits(&number) || parse_integer(number.head(7))? == 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 11)?;
    let p = number.span(7, 10).text();
    ensure_component(("001"..="100").contains(&p.as_str()) || ["120", "121", "888", "999"].contains(&p.as_str()))?;
    luhn::validate(&number).map(|_| ())
}
