// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.nif`: the Spanish tax number (NIF): a DNI, a NIE or a CIF.

use super::cif;
use super::dni;
use super::nie;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("ES") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(number.after(1).drop_last(1)))?;
    ensure(number.len() == 9)?;
    let c0 = number[0];
    if "KLM".contains(c0) {
        ensure(number.last_char()? == dni::calc_check_digit(number.after(1).drop_last(1))?)
    } else if is_digits(&[c0]) {
        dni::validate(&number)
    } else if "XYZ".contains(c0) {
        nie::validate(&number)
    } else {
        cif::validate(&number)
    }
}
