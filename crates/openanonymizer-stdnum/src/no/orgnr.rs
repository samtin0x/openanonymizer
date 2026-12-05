// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.no.orgnr`: the Norwegian organisation number.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(is_digits(&number))?;
    ensure(number.len() == 9)?;
    ensure(weighted_sum(&[3, 2, 7, 6, 5, 4, 3, 2, 1], &number)? % 11 == 0)
}
