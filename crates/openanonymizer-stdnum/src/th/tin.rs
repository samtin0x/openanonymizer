// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.th.tin`: the Thai taxpayer identification number: a company (MOA) or personal (PIN) number.

use super::{moa, pin};
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // a validation error tries the next scheme; any other exception propagates
    moa::validate(v).or_else(|e| if e == Invalid::Malformed { Err(e) } else { pin::validate(v) })
}
