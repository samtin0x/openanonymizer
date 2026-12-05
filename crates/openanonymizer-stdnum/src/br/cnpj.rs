// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.br.cnpj`: the Brazilian company identifier (CNPJ).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = to_upper(&trim(&clean(v, " -./")));
    let body = if number.last() == Some(&'\n') { &number[..number.len() - 1] } else { &number[..] };
    let re_ok = !body.is_empty() && body.iter().all(|&c| is_decimal(c) || c.is_ascii_uppercase());
    if !re_ok || number.starts_with_str("000000000000") {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 14)?;
    let mut values: Vec<i64> = number[..12].iter().map(|&c| c as i64 - 48).collect();
    let w1 = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let d1 = (11 - w1.iter().zip(values.iter()).map(|(w, v)| w * v).sum::<i64>()).rem_euclid(11) % 10;
    values.push(d1);
    let w2 = [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2];
    let d2 = (11 - w2.iter().zip(values.iter()).map(|(w, v)| w * v).sum::<i64>()).rem_euclid(11) % 10;
    ensure(number.tail(2).is(&format!("{d1}{d2}")))
}
