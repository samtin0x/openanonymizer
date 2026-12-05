// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.in_.gstin`: the Indian Goods and Services Tax Identification Number (GSTIN).

use super::pan;
use crate::checksum::luhn;
use crate::prelude::*;

const ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// `^[0-9]{2}[A-Z]{5}[0-9]{4}[A-Z][0-9A-Z]{3}$` on 15 characters.
fn shape_ok(n: &[char]) -> bool {
    let d = |r: &[char]| r.iter().all(char::is_ascii_digit);
    let a = |r: &[char]| r.iter().all(char::is_ascii_uppercase);
    d(&n[..2])
        && a(&n[2..7])
        && d(&n[7..11])
        && a(&n[11..12])
        && n[12..].iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
}

/// The state code: 01 to 37.
fn state_ok(n: &[char]) -> bool {
    n.head(2).parse_i64().is_ok_and(|s| (1..=37).contains(&s))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() == 15)?;
    ensure(shape_ok(&number))?;
    ensure_component(state_ok(&number) && number[12] != '0' && number[13] == 'Z')?;
    pan::validate(&number[2..12])?;
    luhn::validate_in(&number, ALPHABET).map(|_| ())
}
