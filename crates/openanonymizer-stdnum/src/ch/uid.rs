// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.ch.uid`: the Swiss business identifier (UID).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = to_upper(&trim(&clean(v, " -.")));
    if number.len() == 9 && is_digits(&number) {
        let mut n = to_chars("CHE");
        n.extend(number);
        number = n;
    }
    ensure(number.len() == 12)?;
    ensure_component(number.starts_with_str("CHE"))?;
    ensure(is_digits(number.after(3)))?;
    let s = weighted_sum(&[5, 4, 3, 2, 7, 6, 5, 4], number.after(3).drop_last(1))?;
    ensure(is_digit_of(number.last_char()?, (11 - s).rem_euclid(11)))
}
