// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.be.bis`: the Belgian BIS number (for people not in the national register).

use super::nn;
use crate::prelude::*;
use crate::Date;

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = nn::compact(v);
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 11)?;
    nn::birth_date_parts(&number, today)?;
    let m = number.span(2, 4).parse_i64()?;
    ensure_component((20..=32).contains(&m) || (40..=52).contains(&m))
}
