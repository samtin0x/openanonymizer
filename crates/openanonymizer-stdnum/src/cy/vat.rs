// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.cy.vat`: the Cypriot VAT number (Αριθμός Εγγραφής Φ.Π.Α.).

use crate::prelude::*;

fn check_letter(body: &[char]) -> Result<char> {
    const ODD: [i64; 10] = [1, 0, 5, 7, 9, 13, 15, 17, 19, 21];
    let mut s = 0;
    for (i, &c) in body.iter().enumerate() {
        let d = digit_value(c)?;
        s += if i % 2 == 0 { ODD[usize::try_from(d).map_err(|_| Invalid::Malformed)?] } else { d };
    }
    Ok(alphabet_char("ABCDEFGHIJKLMNOPQRSTUVWXYZ", s % 26))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " -")));
    if number.starts_with_str("CY") {
        number = number.after(2).to_vec();
    }
    ensure(is_digits(number.drop_last(1)))?;
    ensure(number.len() == 9)?;
    ensure_component(!number[..2].is("12"))?;
    ensure(number[8] == check_letter(&number[..8])?)
}
