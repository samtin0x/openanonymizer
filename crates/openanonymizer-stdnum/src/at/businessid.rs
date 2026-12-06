// SPDX-License-Identifier: BUSL-1.1
//! `at.businessid`: the Austrian company register number (Firmenbuchnummer, FN).
//!
//! Source: <https://de.wikipedia.org/wiki/Firmenbuch> (Firmenbuchgesetz): the number is written "FN 123456a", a
//! serial of at most six digits followed by a lower-case letter as check character.
//!
//! Input handling (from the fixture records): the "FN" prefix may be written in either case, spaces, hyphens,
//! dots and slashes are separators, longer serials are accepted, and the letter must be lower case but is not
//! checked against the digits.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&clean(v, " -./"));
    if to_upper(number.head(2)).is("FN") {
        number.drain(..2);
    }
    let (letter, digits) = number.split_last().ok_or(Invalid::Number)?;
    ensure(letter.is_ascii_lowercase())?;
    ensure(is_digits(digits))
}
