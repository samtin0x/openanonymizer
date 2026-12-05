// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.be.ssn`: the Belgian social security number (INSZ / NISS): a national number or a BIS number.

use super::bis;
use super::nn;
use crate::prelude::*;
use crate::Date;

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    match bis::validate(v, today) {
        Err(Invalid::Component) => nn::validate(v, today),
        r => r,
    }
}
