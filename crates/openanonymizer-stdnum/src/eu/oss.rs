// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.eu.oss`: the VAT number of the EU One Stop Shop (OSS) and Import One Stop Shop (IOSS).

use crate::prelude::*;

const MEMBER_STATES: &[&str] = &[
    "040", "056", "100", "191", "196", "203", "208", "233", "246", "250", "276", "300", "348", "372", "380", "428",
    "440", "442", "470", "528", "616", "620", "642", "703", "705", "724", "752", "900",
];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("EU") {
        ensure(number.len() == 11)?;
    } else if number.starts_with_str("IM") {
        ensure(number.len() == 12)?;
    } else {
        return Err(Invalid::Component);
    }
    ensure(is_digits(&number[2..]))?;
    ensure_component(MEMBER_STATES.contains(&number[2..5].text().as_str()))
}
