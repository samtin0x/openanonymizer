// SPDX-License-Identifier: BUSL-1.1
//! `tw.ubn`: the Taiwanese unified business number (統一編號), 8 digits with a weighted check.
//!
//! Source: the Ministry of Finance Fiscal Information Agency, "營利事業統一編號檢查碼邏輯修正說明"
//! (<https://www.fia.gov.tw/singlehtml/3?cntId=c4d9cff38c8642ef8872774ee9987283>). The digits are multiplied by
//! 1, 2, 1, 2, 1, 2, 4, 1; the two digits of each product are added, and the total must be divisible by 10. When the
//! seventh digit is 7 its product 28 gives 10, which may count as 1 or as 0, so a total one short of a multiple of
//! 10 also passes.
//! The recorded verdicts keep the divisible-by-10 rule; the agency's 2023 relaxation to divisible-by-5 (for numbers
//! issued from April 2023) is not applied, to match them.
//! Input handling inferred from the recorded verdicts: spaces and hyphens (and their Unicode variants) are
//! separators, surrounding white space is ignored, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 8 && number.iter().all(char::is_ascii_digit))?;
    let mut sum = 0;
    for (&w, &c) in [1, 2, 1, 2, 1, 2, 4, 1].iter().zip(&number) {
        let p = w * digit_value(c)?;
        sum += p / 10 + p % 10;
    }
    ensure(sum % 10 == 0 || (number[6] == '7' && (sum + 1) % 10 == 0))
}
