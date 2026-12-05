// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.no.mva`: the Norwegian VAT number (MVA), the organisation number followed by MVA.

use super::orgnr;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " ")));
    if number.starts_with_str("NO") {
        number = number.after(2).to_vec();
    }
    ensure(number.ends_with(&['M', 'V', 'A']))?;
    orgnr::validate(number.drop_last(3))
}
