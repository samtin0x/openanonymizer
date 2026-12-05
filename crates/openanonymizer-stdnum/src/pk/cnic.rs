// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.pk.cnic`: the Pakistani computerised national identity card number (CNIC).

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "-"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 13)?;
    ensure_component("123456789".contains(number[12]))?;
    ensure_component("1234567".contains(number[0]))
}
