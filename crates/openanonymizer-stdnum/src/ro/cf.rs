// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ro.cf`: the Romanian VAT number (cod fiscal): a CUI, or a CNP for a person.

use super::{cnp, cui};
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    let unprefixed = if number.starts_with_str("RO") { &number[2..] } else { &number[..] };
    match unprefixed.len() {
        13 => cnp::validate(unprefixed),
        2..=10 => cui::validate(&number),
        _ => Err(Invalid::Number),
    }
}
