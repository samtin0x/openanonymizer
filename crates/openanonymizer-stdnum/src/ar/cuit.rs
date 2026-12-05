// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ar.cuit`: the Argentinian tax number (CUIT).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 11)?;
    ensure(is_digits(&number))?;
    let tp = number.head(2).text();
    ensure_component(["20", "23", "24", "27", "30", "33", "34", "50", "51", "55"].contains(&tp.as_str()))?;
    let check = weighted_sum(&[5, 4, 3, 2, 7, 6, 5, 4, 3, 2], number.drop_last(1))? % 11;
    let c = usize::try_from(11 - check).ok().and_then(|i| "012345678990".chars().nth(i)).ok_or(Invalid::Malformed)?;
    ensure(c == number.last_char()?)
}
