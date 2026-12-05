// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ec.ruc`: the Ecuadorian taxpayer number (RUC).

use super::ci;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    ensure(number.len() == 13)?;
    ensure(is_digits(&number))?;
    ensure_component(ci::province_ok(&number))?;
    let natural = |n: &[char]| -> Result<()> {
        ensure_component(!n[10..].is("000"))?;
        ci::validate(&n[..10])
    };
    let public = |n: &[char]| -> Result<()> {
        ensure_component(!n[9..].is("0000"))?;
        ensure(weighted_sum(&[3, 2, 7, 6, 5, 4, 3, 2, 1], &n[..9])? % 11 == 0)
    };
    let juridical = |n: &[char]| -> Result<()> {
        ensure_component(!n[10..].is("000"))?;
        ensure(weighted_sum(&[4, 3, 2, 7, 6, 5, 4, 3, 2, 1], &n[..10])? % 11 == 0)
    };
    let c = number[2];
    if c < '6' {
        natural(&number)
    } else if c == '6' {
        match public(&number) {
            Err(Invalid::Malformed) => Err(Invalid::Malformed),
            Err(_) => natural(&number),
            ok => ok,
        }
    } else if c == '9' {
        match public(&number) {
            Err(Invalid::Malformed) => Err(Invalid::Malformed),
            Err(_) => juridical(&number),
            ok => ok,
        }
    } else {
        Err(Invalid::Component)
    }
}
