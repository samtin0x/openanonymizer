// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.es.nie`: the Spanish foreigner's identity number (NIE).

use super::dni;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = dni::compact(v);
    if !is_digits(number.after(1).drop_last(1)) || !matches!(number.first(), Some('X' | 'Y' | 'Z')) {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 9)?;
    let body = number.drop_last(1);
    let mut d = to_chars(&index_in("XYZ", body.char_at(0)?)?.to_string());
    d.extend(body.after(1));
    ensure(dni::calc_check_digit(&d)? == number.last_char()?)
}
