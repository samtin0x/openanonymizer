// SPDX-License-Identifier: BUSL-1.1
//! `eu.oss`: the VAT identification number of the EU One Stop Shop special schemes (`EU…` and `IM…`).
//!
//! Source: Implementing Regulation (EU) 2020/194 and the Commission's OSS guidance
//! (<https://vat-one-stop-shop.ec.europa.eu/system/files/2021-07/OSS_guidelines_en.pdf>): `EUxxxyyyyyz` and
//! `IMxxxyyyyyyz`, where `xxx` is the ISO 3166 numeric code of the Member State of identification, `y` the number
//! it assigns and `z` a check digit. The check digit's algorithm is not published, so it is not verified. Code
//! 900, not a Member State's ISO code, is also accepted, as the fixture records.

use crate::prelude::*;

/// The ISO 3166-1 numeric codes of the Member States, and 900.
const MEMBER_STATES: [&str; 28] = [
    "040", "056", "100", "191", "196", "203", "208", "233", "246", "250", "276", "300", "348", "372", "380", "428",
    "440", "442", "470", "528", "616", "620", "642", "703", "705", "724", "752", "900",
];

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Spaces and hyphens are dropped, letters read in either case (fixture).
    let number = trim(&to_upper(&clean(v, " -")));
    let length = if number.starts_with_str("EU") {
        11
    } else if number.starts_with_str("IM") {
        12
    } else {
        return Err(Invalid::Number);
    };
    let digits = number.after(2);
    ensure(is_digits(digits))?;
    ensure(number.len() == length)?;
    let state = digits.head(3).text();
    ensure_component(MEMBER_STATES.contains(&state.as_str()))
}
