// SPDX-License-Identifier: BUSL-1.1
//! `ua.edrpou`: the Ukrainian enterprise code of the state register (код ЄДРПОУ), 8 digits ending in a check digit.
//!
//! Source: the State Statistics Service register (<https://ukrstat.gov.ua/menu/edrpou.htm>; eight-digit serial code,
//! <https://uk.wikipedia.org/wiki/Код_ЄДРПОУ>) and its check-digit rule: the first seven digits weighted 1 to 7 (for
//! codes between 30000000 and 60000000 the weights are 7, 1, 2, 3, 4, 5, 6), summed modulo 11; a remainder of 10 is
//! recomputed with every weight raised by 2, and a second remainder of 10 gives 0.
//! Input handling inferred from the recorded verdicts: spaces (and their Unicode variants) are separators,
//! surrounding white space is ignored, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " "));
    ensure(number.len() == 8 && number.iter().all(char::is_ascii_digit))?;
    let value = number.parse_i64()?;
    let weights: [i64; 7] =
        if 30_000_000 < value && value < 60_000_000 { [7, 1, 2, 3, 4, 5, 6] } else { [1, 2, 3, 4, 5, 6, 7] };
    let mut check = weighted_sum(&weights, &number)? % 11;
    if check == 10 {
        check = weighted_sum(&weights.map(|w| w + 2), &number)? % 11 % 10;
    }
    ensure(is_digit_of(number[7], check))
}
