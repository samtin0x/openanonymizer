// SPDX-License-Identifier: BUSL-1.1
// Derived from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong), used under BUSL-1.1 with his
// permission; modified 2026. See NOTICE in this crate.
//! `stdnum.br.cpf`: the Brazilian individual taxpayer number (CPF).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 11)?;
    let mut d1 = 0;
    let mut d2 = 0;
    for (i, &c) in (0i64..).zip(number.iter().take(9)) {
        let d = digit_value(c)?;
        d1 += (10 - i) * d;
        d2 += (11 - i) * d;
    }
    let d1 = (11 - d1).rem_euclid(11) % 10;
    let d2 = (11 - (d2 + 2 * d1)).rem_euclid(11) % 10;
    ensure(number.tail(2).is(&format!("{d1}{d2}")))
}
