// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.th.moa`: the Thai Memorandum of Association number (a company tax ID).

use super::pin;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 13)?;
    ensure(is_digits(&number))?;
    ensure_component(number[0] == '0')?;
    ensure(is_digit_of(number[12], pin::check_digit(&number)?))
}
