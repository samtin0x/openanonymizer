// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.nz.ird`: the New Zealand inland revenue number (IRD).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("NZ") {
        number = number.after(2).to_vec();
    }
    ensure(number.len() == 8 || number.len() == 9)?;
    ensure(is_digits(&number))?;
    let n = parse_integer(&number)?;
    ensure_component(10_000_000 < n && n < 150_000_000)?;
    let body = pad_zeros(number.drop_last(1), 8);
    let mut s = (-weighted_sum(&[3, 2, 7, 6, 5, 4, 3, 2], &body)?).rem_euclid(11);
    if s == 10 {
        s = (-weighted_sum(&[7, 4, 3, 2, 5, 2, 7, 6], &body)?).rem_euclid(11);
    }
    ensure(is_digit_of(number.last_char()?, s))
}
