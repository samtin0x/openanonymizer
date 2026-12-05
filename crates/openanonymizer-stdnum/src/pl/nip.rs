// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.pl.nip`: the Polish tax number (NIP).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("PL") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    ensure(weighted_sum(&[6, 5, 7, 2, 3, 4, 5, 6, 7, -1], &number)?.rem_euclid(11) == 0)
}
