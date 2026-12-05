// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.lu.tva`: the Luxembourg VAT number (numéro d'identification à la taxe sur la valeur ajoutée).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " :.-")));
    if number.starts_with_str("LU") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(&number))?;
    ensure(number.len() == 8)?;
    ensure(number.head(6).parse_i64()? % 89 == number.span(6, 8).parse_i64()?)
}
