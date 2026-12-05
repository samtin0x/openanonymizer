// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.si.maticna`: the Slovenian company registration number (matična številka).

use crate::prelude::*;

fn compact(v: &[char]) -> Vec<char> {
    let number = to_upper(&trim(&clean(v, ". ")));
    if number.len() == 10 && number.ends_with(&['0', '0', '0']) {
        number[..7].to_vec()
    } else {
        number
    }
}

/// `^([A-Za-z0-9]\d{2})?$`: nothing, or a business unit code after the seven-digit number.
fn unit_ok(unit: &[char]) -> bool {
    let body = if unit.last() == Some(&'\n') { &unit[..unit.len() - 1] } else { unit };
    body.is_empty() || (body.len() == 3 && body[0].is_ascii_alphanumeric() && body[1..].iter().all(|&c| is_decimal(c)))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    ensure(matches!(number.len(), 7 | 10))?;
    ensure(is_digits(&number[..6]))?;
    ensure(unit_ok(&number[7..]))?;
    let remainder = (-weighted_sum(&[7, 6, 5, 4, 3, 2], &number)?).rem_euclid(11);
    ensure(remainder != 0 && is_digit_of(number[6], remainder % 10))
}
