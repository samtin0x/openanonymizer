// SPDX-License-Identifier: BUSL-1.1
//! `jp.cn`: the Japanese Corporate Number (法人番号), 13 digits with a leading check digit.
//
// Source: National Tax Agency, "法人番号の指定等に関する省令" art. 1 / Corporate Number Publication Site,
// https://www.houjin-bangou.nta.go.jp/en/setsumei/ : the check digit is 9 - (sum of Pn * Qn mod 9), where Pn is
// the n-th digit of the 12-digit base counted from the right and Qn is 1 for odd n and 2 for even n.
// Input handling (from the recorded verdicts): spaces and hyphens are separators, surrounding white space is
// ignored, and only ASCII digits (after folding full-width ones) count.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 13 && is_digits(&number))?;
    let mut sum = 0;
    for (n, &c) in number.after(1).iter().rev().enumerate() {
        // n counts from 0 here, so odd positions in the specification are even `n`.
        sum += digit_value(c)? * if n % 2 == 0 { 1 } else { 2 };
    }
    ensure(digit_value(number.char_at(0)?)? == 9 - sum % 9)
}
