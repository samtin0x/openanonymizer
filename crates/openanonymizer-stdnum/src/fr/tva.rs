// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.fr.tva`: the French VAT number (numéro de TVA intracommunautaire).

use super::siren;
use crate::prelude::*;

const ALPHABET: &str = "0123456789ABCDEFGHJKLMNPQRSTUVWXYZ";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -.")));
    if number.starts_with_str("FR") {
        number = number.after(2).to_vec();
    }
    ensure(number.head(2).iter().all(|&c| ALPHABET.contains(c)))?;
    ensure(is_digits(number.after(2)))?;
    ensure(number.len() == 11)?;
    if !number[2..5].is("000") {
        siren::validate(&number[2..])?;
    }
    if is_digits(&number) {
        let mut tail = number[2..].to_vec();
        tail.extend(['1', '2']);
        ensure(parse_integer(&number[..2])? == parse_integer(&tail)? % 97)
    } else {
        let (a, b) = (index_in(ALPHABET, number[0])?, index_in(ALPHABET, number[1])?);
        let check = if number[0].is_ascii_digit() { a * 24 + b - 10 } else { a * 34 + b - 100 };
        let body = parse_integer(&number[2..])?;
        ensure((body + 1 + i128::from(check.div_euclid(11))).rem_euclid(11) == i128::from(check.rem_euclid(11)))
    }
}
