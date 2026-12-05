// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.nl.btw`: the Dutch VAT number (btw-identificatienummer).

use super::bsn;
use crate::checksum::mod97;
use crate::prelude::*;

fn compact(v: &[char]) -> Vec<char> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("NL") {
        number = number.after(2).to_vec();
    }
    let mut out = bsn::compact(number.drop_last(3));
    out.extend(number.tail(3));
    out
}

/// A positive number of ASCII digits.
fn positive(v: &[char]) -> Result<()> {
    if !is_digits(v) || parse_integer(v)? <= 0 {
        return Err(Invalid::Number);
    }
    Ok(())
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = compact(v);
    positive(number.head(9))?;
    positive(number.after(10))?;
    ensure(number.len() == 12)?;
    ensure(number[9] == 'B')?;
    let mut prefixed = to_chars("NL");
    prefixed.extend_from_slice(&number);
    let personal = bsn::validate(&number[..9]).is_ok();
    ensure(personal || mod97::mod_97_10_checksum(&prefixed).is_ok_and(|c| c == 1))
}
