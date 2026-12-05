// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.iban`: international bank account numbers (the MOD 97-10 check, the per-country BBAN layout and the
//! national checks of the countries that have one).

use crate::checksum::mod97;
use crate::prelude::*;
use crate::tables;

pub(crate) fn compact(v: &[char]) -> Vec<char> {
    to_upper(&trim(&clean(v, " -.")))
}

fn bban_ok(structure: &[(usize, u8)], bban: &[char]) -> bool {
    let mut i = 0;
    for &(n, k) in structure {
        for _ in 0..n {
            let Some(&c) = bban.get(i) else { return false };
            let ok = match k {
                b'n' => c.is_ascii_digit(),
                b'a' => c.is_ascii_uppercase(),
                _ => c.is_ascii_alphanumeric(),
            };
            if !ok {
                return false;
            }
            i += 1;
        }
    }
    ends_at(bban, i)
}

/// stdnum.iban.validate
pub(crate) fn validate(v: &[char], check_country: bool) -> Result<Vec<char>> {
    let number = compact(v);
    let rot = [number.after(4), number.head(4)].concat();
    let ck = mod97::mod_97_10_checksum(&rot).map_err(|_| Invalid::Number)?;
    ensure(ck == 1)?;
    if number.len() < 2 {
        return Err(Invalid::Component);
    }
    let cc = number[..2].text();
    let Some(&(_, structure)) = tables::IBAN_BBAN.iter().find(|(c, _)| *c == cc) else {
        return Err(Invalid::Component);
    };
    ensure(bban_ok(structure, number.after(4)))?;
    if check_country {
        match cc.as_str() {
            "BE" => crate::be::iban::validate(&number)?,
            "ES" => crate::es::iban::validate(&number)?,
            "ME" => crate::me::iban::validate(&number)?,
            "NO" => crate::no::iban::validate(&number)?,
            _ => {}
        }
    }
    Ok(number)
}
