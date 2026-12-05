// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.de.idnr`: the German tax identification number (Steuer-IdNr).

use crate::checksum::mod11;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -./,"));
    ensure(number.len() == 11)?;
    ensure(is_digits(&number))?;
    ensure(!number.starts_with_str("0"))?;
    // counter over the first ten characters (insertion order does not matter: only the values > 1)
    let mut counts: Vec<(char, usize)> = Vec::new();
    for &c in &number[..10] {
        match counts.iter_mut().find(|(x, _)| *x == c) {
            Some((_, n)) => *n += 1,
            None => counts.push((c, 1)),
        }
    }
    let multi: Vec<usize> = counts.iter().filter(|(_, n)| *n > 1).map(|(_, n)| *n).collect();
    ensure(multi.len() == 1 && (multi[0] == 2 || multi[0] == 3))?;
    mod11::mod_11_10(&number)
}
