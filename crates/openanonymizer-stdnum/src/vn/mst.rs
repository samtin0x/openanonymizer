// SPDX-License-Identifier: BUSL-1.1
//! `vn.mst`: the Vietnamese tax code (mã số thuế), 10 digits, or 13 with a dependent unit's number.
//!
//! Source: Circular 79/1998/TT-BTC of the Ministry of Finance, section II and appendix 1
//! (<https://caselaw.vn/van-ban-phap-luat/273568-thong-tu-79-1998-tt-btc-huong-dan-thi-hanh-quyet-dinh-75-1998-qd-ttg-quy-dinh-ve-ma-so-doi-tuong-nop-thue-do-bo-tai-chinh-ban-hanh>),
//! whose structure N1N2-N3..N9-N10(-N11N12N13) Circular 105/2020/TT-BTC keeps: N1..N9 weighted 31, 29, 23, 19,
//! 17, 13, 7, 5, 3 and summed; a sum divisible by 11 is never issued, otherwise N10 is 10 minus the remainder;
//! N11..N13 number the dependent units from 001 to 999.
//! Input handling inferred from the recorded verdicts: spaces, hyphens and dots (and their Unicode variants) are
//! separators, surrounding white space is ignored, full-width digits count as digits, other scripts' digits do not.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -."));
    ensure(matches!(number.len(), 10 | 13) && number.iter().all(char::is_ascii_digit))?;
    let remainder = weighted_sum(&[31, 29, 23, 19, 17, 13, 7, 5, 3], &number)? % 11;
    ensure(remainder != 0 && is_digit_of(number[9], 10 - remainder))?;
    ensure_component(number.len() == 10 || !number.after(10).is("000"))
}
