// SPDX-License-Identifier: BUSL-1.1
//! `pk.cnic`: the Pakistani Computerised National Identity Card number (CNIC), 13 digits written `#####-#######-#`.
//!
//! Source: NADRA's CNIC layout as described in "Computerised National Identity Card",
//! <https://en.wikipedia.org/wiki/Computerised_National_Identity_Card>: the first digit is the province or territory
//! of the applicant (1 to 7), the first five digits the locality, and the last digit the holder's gender (odd for
//! men, even for women). There is no check digit.
//!
//! Input handling (from the recorded verdicts): hyphens are separators, spaces are not; white space around the
//! number is ignored; a final 0 is not accepted as a gender digit, and only the province codes 1 to 7 are.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, "-"));
    ensure(is_digits(&number) && number.len() == 13)?;
    ensure_component(('1'..='7').contains(&number[0]))?;
    ensure_component(number[12] != '0')
}
