// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.cif`: the Spanish company tax number (CIF).

use super::dni;
use crate::checksum::luhn;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = dni::compact(v);
    ensure(is_digits(number.after(1).drop_last(1)))?;
    ensure(number.len() == 9)?;
    if "ABCDEFGHJNPQRSUVW".contains(number[0]) {
        let check = luhn::calc_check_digit(number.after(1).drop_last(1))?;
        let letter = alphabet_char("JABCDEFGHI", digit_value(check)?);
        let last = number.last_char()?;
        ensure(last == check || last == letter)
    } else {
        Err(Invalid::Number)
    }
}
