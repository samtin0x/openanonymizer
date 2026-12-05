// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.ro.onrc`: the Romanian trade register number (Registrul Comerţului).
//!
//! The current format (2024) is 14 digits after the entity letter; the old one is `J40/12345/1998`.

use crate::prelude::*;
use crate::Date;

fn county_ok(county: i64, allow_zero: bool) -> bool {
    (1..=40).contains(&county) || county == 51 || county == 52 || (allow_zero && county == 0)
}

/// `[ /\\-]+` replaced by one `/`.
fn slashes(v: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(v.len());
    let mut in_run = false;
    for &c in v {
        let sep = " /\\-".contains(c);
        if !sep {
            out.push(c);
        } else if !in_run {
            out.push('/');
        }
        in_run = sep;
    }
    out
}

fn compact(v: &[char]) -> Vec<char> {
    let mut number = slashes(&trim(&to_upper(&clean(v, ""))));
    if number.span(1, 2) == ['/'] {
        number.remove(1);
    }
    if number.span(2, 3) == ['/'] {
        number.insert(1, '0');
    }
    full_date_to_year(&number).unwrap_or(number)
}

/// `^([A-Z][0-9]+/[0-9]+/)\d{2}[.]\d{2}[.](\d{4})$`: an old number with a full registration date keeps its year.
fn full_date_to_year(n: &[char]) -> Option<Vec<char>> {
    let ascii = |r: &[char]| !r.is_empty() && r.iter().all(char::is_ascii_digit);
    let dec = |r: &[char]| r.iter().all(|&c| is_decimal(c));
    if !n.first()?.is_ascii_uppercase() {
        return None;
    }
    let s1 = 1 + n[1..].iter().position(|&c| c == '/')?;
    let s2 = s1 + 1 + n[s1 + 1..].iter().position(|&c| c == '/')?;
    let date = &n[s2 + 1..];
    let date_ok =
        date.len() == 10 && dec(&date[..2]) && date[2] == '.' && dec(&date[3..5]) && date[5] == '.' && dec(&date[6..]);
    if !(ascii(&n[1..s1]) && ascii(&n[s1 + 1..s2]) && date_ok) {
        return None;
    }
    let mut out = n[..=s2].to_vec();
    out.extend_from_slice(&date[6..]);
    Some(out)
}

/// `^[A-Z][0-9]+/[0-9]+/[0-9]+$`, then the county, serial and year checks.
fn validate_old_format(n: &[char]) -> Result<()> {
    let parts: Vec<&[char]> = n[1..].split(|&c| c == '/').collect();
    let ascii = |r: &[char]| !r.is_empty() && r.iter().all(char::is_ascii_digit);
    ensure(n[0].is_ascii_uppercase() && parts.len() == 3 && parts.iter().all(|p| ascii(p)))?;
    let (county, serial, year) = (parts[0], parts[1], parts[2]);
    ensure(serial.len() <= 5)?;
    ensure_component(matches!(county.len(), 1 | 2) && county_ok(county.parse_i64()?, false))?;
    ensure(year.len() == 4)?;
    let year = parse_integer(year)?;
    ensure_component((1990..=2024).contains(&year))
}

fn validate_new_format(n: &[char], today: Date) -> Result<()> {
    ensure(is_digits(n.after(1)))?;
    ensure(n.len() == 14)?;
    let year = n.span(1, 5).parse_i64()?;
    ensure_component(year >= 1990 && year <= i64::from(today.0))?;
    let county = n.span(11, 13).parse_i64()?;
    ensure_component(match year {
        ..2024 => county_ok(county, false),
        2024 => county_ok(county, true),
        _ => county == 0,
    })?;
    let mut sum = i64::from(n[0] as u32 % 10);
    for &c in &n[1..13] {
        sum += digit_value(c)?;
    }
    ensure(is_digit_of(n[13], sum % 10))
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = compact(v);
    ensure_component(number.head(1).iter().all(|&c| "JFC".contains(c)))?;
    if number.contains(&'/') {
        validate_old_format(&number)
    } else {
        validate_new_format(&number, today)
    }
}
