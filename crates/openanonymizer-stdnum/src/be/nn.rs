// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.be.nn`: the Belgian national number (Rijksregisternummer).

use crate::prelude::*;
use crate::Date;

pub(crate) fn compact(v: &[char]) -> Vec<char> {
    trim(&clean(v, " -."))
}

fn checksum(number: &[char], today: Date) -> Result<i64> {
    let mut numbers = vec![number.to_vec()];
    if number.head(2).parse_i64()? + 2000 <= i64::from(today.0) {
        let mut n = vec!['2'];
        n.extend_from_slice(number);
        numbers.push(n);
    }
    for (century, n) in [1900i64, 2000].iter().zip(numbers.iter()) {
        if 97 - parse_integer(n.drop_last(2))?.rem_euclid(97) == parse_integer(n.tail(2))? {
            return Ok(*century);
        }
    }
    Err(Invalid::Number)
}

/// stdnum.be.nn._`get_birth_date_parts`
pub(crate) fn birth_date_parts(number: &[char], today: Date) -> Result<(Option<i64>, Option<i64>, Option<i64>)> {
    let century = checksum(number, today)?;
    let six = number.head(6).text();
    if ["000001", "002001", "004001"].contains(&six.as_str()) {
        return Ok((None, None, None));
    }
    let year = number.head(2).parse_i64()? + century;
    let month = number.span(2, 4).parse_i64()? % 20;
    let day = number.span(4, 6).parse_i64()?;
    if month == 0 {
        return Ok((Some(year), None, None));
    }
    if month > 12 {
        return Err(Invalid::Component);
    }
    if day == 0 || day > days_in_month(year, month) {
        return Ok((Some(year), Some(month), None));
    }
    Ok((Some(year), Some(month), Some(day)))
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = compact(v);
    if !is_digits(&number) || parse_integer(&number)? <= 0 {
        return Err(Invalid::Number);
    }
    ensure(number.len() == 11)?;
    birth_date_parts(&number, today)?;
    ensure_component((0..=12).contains(&number.span(2, 4).parse_i64()?))
}

pub(crate) fn birth_date(v: &[char], today: Date) -> Result<Option<Date>> {
    let number = compact(v);
    let (y, m, d) = birth_date_parts(&number, today)?;
    match (y, m, d) {
        (Some(y), Some(m), Some(d)) if y != 0 => Ok(Some(calendar_date(y, m, d).map_err(|_| Invalid::Malformed)?)),
        _ => Ok(None),
    }
}
