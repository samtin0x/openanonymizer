// SPDX-License-Identifier: BUSL-1.1
//! `ro.onrc`: the Romanian trade register number (număr de ordine în registrul comerțului), in the older
//! `J40/1234/2010` form or the 14-character form introduced under Legea 265/2022.
//!
//! Sources: Oficiul Național al Registrului Comerțului, "Ce reprezintă și cum se obțin numărul de ordine în
//! registrul comerțului", <https://www.onrc.ro/index.php/ro/ce-reprezinta-si-cum-se-obtin-numarul-de-ordine-in-registrul-comertului-cui-ul-si-cif-ul>
//! (the older form: register type, county code, serial number within the year, year of registration), and ONRC's
//! notice on the new format `YAAAAXXXXXXJJC`, as published in
//! <https://www.fiscalitatea.ro/onrc-informatii-privind-noul-format-a-numarului-de-ordine-din-registrul-comertului-23681/>:
//! `Y` the register (J legal persons, F authorised natural persons and individual or family enterprises,
//! C cooperatives), `AAAA` the registration year, `XXXXXX` the zero-padded serial, `JJ` the county code (00 for
//! registrations after 26 July 2024) and `C` a control digit. The trade register exists since Legea 26/1990, so no
//! registration predates 1990.
//!
//! The notice does not publish the control digit's algorithm. The recorded verdicts agree with: the character code
//! of the register letter plus the twelve digits, modulo 10. Also from the recorded verdicts: white space around the
//! number is ignored, the letter may be lower case and spaces may follow it; the older form takes a serial of at most five digits and
//! either a year or a `DD.MM.YYYY` registration date.

use crate::prelude::*;
use crate::Date;

/// The county codes: the 41 counties and Bucharest (1 to 40, then 51 Călărași and 52 Giurgiu).
fn is_county(code: i64) -> bool {
    (1..=40).contains(&code) || code == 51 || code == 52
}

fn is_register(c: char) -> bool {
    matches!(c, 'J' | 'F' | 'C')
}

fn all_ascii_digits(v: &[char]) -> bool {
    !v.is_empty() && v.iter().all(char::is_ascii_digit)
}

/// A registration year: from 1990 to the current year.
fn check_year(year: i64, today: Date) -> Result<()> {
    ensure_component((1990..=i64::from(today.0)).contains(&year))
}

/// `YAAAAXXXXXXJJC`.
fn validate_new(number: &[char], today: Date) -> Result<()> {
    ensure(number.len() == 14 && all_ascii_digits(&number[1..]))?;
    let year = number.span(1, 5).parse_i64()?;
    check_year(year, today)?;
    let county = number.span(11, 13).parse_i64()?;
    ensure_component(is_county(county) || (county == 0 && year >= 2024))?;
    let sum = i64::from(u32::from(number[0])) + number[1..13].iter().map(|&c| digit_value(c)).sum::<Result<i64>>()?;
    ensure(is_digit_of(number[13], sum % 10))
}

/// `Y<county>/<serial>/<year>` or `Y<county>/<serial>/<DD.MM.YYYY>`.
fn validate_old(number: &[char], today: Date) -> Result<()> {
    let parts: Vec<&[char]> = number[1..].split(|&c| c == '/').collect();
    let [county, serial, date] = parts[..] else {
        return Err(Invalid::Number);
    };
    ensure(all_ascii_digits(county) && county.len() <= 2)?;
    ensure(all_ascii_digits(serial) && serial.len() <= 5)?;
    ensure_component(is_county(county.parse_i64()?))?;
    let year = match date.len() {
        4 => {
            ensure(all_ascii_digits(date))?;
            date.parse_i64()?
        }
        10 => {
            ensure(date[2] == '.' && date[5] == '.')?;
            let (day, month, year) = (date.span(0, 2), date.span(3, 5), date.span(6, 10));
            ensure(all_ascii_digits(day) && all_ascii_digits(month) && all_ascii_digits(year))?;
            let year = year.parse_i64()?;
            calendar_date(year, month.parse_i64()?, day.parse_i64()?)?;
            year
        }
        _ => return Err(Invalid::Number),
    };
    check_year(year, today)
}

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let mut number = trim(&to_upper(&clean(v, "")));
    ensure(is_register(number.char_at(0)?))?;
    // Spaces between the register letter and the rest are ignored.
    let rest = trim_start_char(&number[1..], ' ');
    number.truncate(1);
    number.extend(rest);
    if number.contains(&'/') {
        validate_old(&number, today)
    } else {
        validate_new(&number, today)
    }
}
