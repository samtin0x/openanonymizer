// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.dni`: the Spanish national identity number (DNI).

use crate::prelude::*;

pub(crate) fn compact(v: &[char]) -> Vec<char> {
    trim(&to_upper(&clean(v, " -")))
}

pub(crate) fn calc_check_digit(v: &[char]) -> Result<char> {
    let n = parse_integer(v)?;
    Ok(alphabet_char("TRWAGMYFPDXBNJZSQVHLCKE", n.rem_euclid(23)))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    ensure(is_digits(number.drop_last(1)))?;
    ensure(number.len() == 9)?;
    ensure(calc_check_digit(number.drop_last(1))? == number.last_char()?)
}
