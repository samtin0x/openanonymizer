// SPDX-License-Identifier: BUSL-1.1
//! `fi.hetu`: the Finnish personal identity code (henkilötunnus, HETU), `DDMMYYCZZZQ`.
//!
//! Source: the Digital and Population Data Services Agency, <https://dvv.fi/en/personal-identity-code>: the birth
//! date, a century sign (`+` 1800s; `-`, `Y`, `X`, `W`, `V`, `U` 1900s; `A`, `B`, `C`, `D`, `E`, `F` 2000s, the
//! letters other than `A` added in 2023, see <https://en.wikipedia.org/wiki/National_identification_number#Finland>),
//! an individual number from 002 to 899 and a control character: the remainder of the nine-digit number
//! `DDMMYYZZZ` divided by 31, looked up in `0123456789ABCDEFHJKLMNPRSTUVWXY`.

use crate::prelude::*;

const CONTROL: &str = "0123456789ABCDEFHJKLMNPRSTUVWXY";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // As the fixture records: surrounding white space is ignored, letters are read in either case and nothing
    // inside is dropped; the first digits of the day and the month are ASCII 0-3 and 0-1 (full-width digits
    // count as ASCII), the other digits may be decimal digits of any script.
    let number = trim(&to_upper(&clean(v, "")));
    ensure(number.len() == 11)?;
    let (date, sign, individual, control) = (&number[..6], number[6], &number[7..10], number[10]);
    ensure(matches!(date[0], '0'..='3') && matches!(date[2], '0' | '1'))?;
    ensure(date.iter().chain(individual).all(|&c| is_decimal(c)))?;
    let century = match sign {
        '+' => 1800,
        '-' | 'Y' | 'X' | 'W' | 'V' | 'U' => 1900,
        'A'..='F' => 2000,
        _ => return Err(Invalid::Number),
    };
    let day = date.span(0, 2).parse_i64()?;
    let month = date.span(2, 4).parse_i64()?;
    let year = century + date.span(4, 6).parse_i64()?;
    calendar_date(year, month, day)?;
    ensure_component((2..=899).contains(&individual.parse_i64()?))?;
    let mut nine = date.to_vec();
    nine.extend_from_slice(individual);
    ensure(control == alphabet_char(CONTROL, nine.parse_i64()? % 31))
}
