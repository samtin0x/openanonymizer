// SPDX-License-Identifier: BUSL-1.1
//! `no.mva`: the Norwegian VAT number (merverdiavgift), the organisation number followed by `MVA`.
//
// Source: Skatteetaten, "Merverdiavgiftsregisteret" / invoice requirements (bokføringsforskriften § 5-1-1), e.g.
// https://www.skatteetaten.no/bedrift-og-organisasjon/avgifter/mva/ : a VAT-registered business states its
// organisation number followed by the letters MVA; the optional country prefix NO is used in international trade.
// Input handling (from the recorded verdicts): spaces are separators, letters may be lower case, and surrounding
// white space is ignored.

use super::orgnr;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, " ")));
    if number.starts_with_str("NO") {
        number = number.after(2).to_vec();
    }
    ensure(number.len() == 12 && number.tail(3).is("MVA"))?;
    let digits = number.head(9);
    ensure(digits.iter().all(char::is_ascii_digit))?;
    ensure(orgnr::check_digit_ok(digits)?)
}
