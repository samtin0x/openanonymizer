// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.us.ein`: the United States Employer Identification Number (EIN).

use crate::prelude::*;

/// The two-digit prefixes the IRS assigns to its campuses (python-stdnum `us/ein.dat`).
const CAMPUS_PREFIXES: &[&str] = &[
    "01", "02", "03", "04", "05", "06", "10", "11", "12", "13", "14", "15", "16", "20", "21", "22", "23", "24", "25",
    "26", "27", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46",
    "47", "48", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63", "64", "65", "66",
    "67", "68", "71", "72", "73", "74", "75", "76", "77", "80", "81", "82", "83", "84", "85", "86", "87", "88", "90",
    "91", "92", "93", "94", "95", "98", "99",
];

/// `^[0-9]{2}-?[0-9]{7}$`
fn shape_ok(s: &[char]) -> bool {
    let digits = |r: &[char]| r.iter().all(char::is_ascii_digit);
    let body = if s.get(2) == Some(&'-') { [&s[..2], &s[3..]].concat() } else { s.to_vec() };
    s.len() >= 2 && digits(&s[..2]) && ends_at(&body, 9) && digits(&body[..9])
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    ensure(shape_ok(&trim(&clean(v, ""))))?;
    let number = trim(&clean(v, "-"));
    ensure_component(CAMPUS_PREFIXES.contains(&number.head(2).text().as_str()))
}
