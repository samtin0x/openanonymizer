// SPDX-License-Identifier: BUSL-1.1
//! `se.personnummer`: the Swedish personal identity number (personnummer) or coordination number
//! (samordningsnummer): a birth date, a three-digit birth number and a Luhn check digit.
//!
//! Source: Skatteverket, "Personnummer" (SKV 704),
//! <https://www.skatteverket.se/download/18.1e6d5f87115319ffba380001857/1708607303743/70408.pdf>, and
//! "Samordningsnummer", <https://www.skatteverket.se/privat/folkbokforing/samordningsnummer.4.5c281c7015abecc2e20111b.html>:
//! the number is written `YYMMDD-NNNC`, the hyphen becoming `+` in the year the holder turns 100; the full form
//! puts the century first (`YYYYMMDD-NNNC`); the check digit `C` is the modulus 10 (Luhn) digit of the other nine.
//! A coordination number (the day plus 60) is a different number and is not accepted here.
//!
//! Input handling (from the recorded verdicts): spaces are removed anywhere, hyphens within the date are dropped,
//! no other white space is ignored; a two-digit year is placed in the latest century that does not put it after
//! the current year (the `+` sign one century earlier).

use crate::checksum::luhn;
use crate::prelude::*;
use crate::Date;

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = clean(v, " ");
    // The optional sign stands before the last four digits; hyphens grouping the date before it are dropped.
    let sign = number.len().checked_sub(5).map(|i| number[i]).filter(|&c| c == '-' || c == '+');
    let digits: Vec<char> = match sign {
        Some(_) => {
            let (date, rest) = number.split_at(number.len() - 5);
            date.iter().copied().filter(|&c| c != '-').chain(rest[1..].iter().copied()).collect()
        }
        None => number,
    };
    ensure(digits.iter().all(char::is_ascii_digit) && matches!(digits.len(), 10 | 12))?;
    let short = digits.tail(10);
    let yy = short.span(0, 2).parse_i64()?;
    let year = if digits.len() == 12 {
        digits.head(4).parse_i64()?
    } else {
        let this_year = i64::from(today.0);
        let year = this_year - (this_year - yy).rem_euclid(100);
        if sign == Some('+') {
            year - 100
        } else {
            year
        }
    };
    let month = short.span(2, 4).parse_i64()?;
    let day = short.span(4, 6).parse_i64()?;
    calendar_date(year, month, day)?;
    luhn::validate(short).map(|_| ())
}
