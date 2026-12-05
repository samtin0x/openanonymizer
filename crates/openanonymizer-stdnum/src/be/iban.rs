// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.be.iban`: the Belgian part of an IBAN: the account check digits and the bank code.

use crate::iban;
use crate::prelude::*;
use crate::tables;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = iban::validate(v, false)?;
    ensure_component(number.starts_with_str("BE"))?;
    let check = parse_integer(number.after(4).drop_last(2))? % 97;
    let check = if check == 0 { 97 } else { check };
    ensure(number.tail(2).is(&format!("{check:02}")))?;
    let code = number.span(4, 7).text();
    ensure_component(tables::BE_BANKS.binary_search(&code.as_str()).is_ok())
}
