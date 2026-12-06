// SPDX-License-Identifier: BUSL-1.1
//! `it.codicefiscale`: the Italian fiscal code, 16 characters for a person (or 11 digits, the partita IVA, for an
//! entity).
//
// Source: Decreto del Ministro delle Finanze 23 dicembre 1976 (G.U. n. 345 del 29/12/1976), "Sistemi di
// codificazione dei soggetti da iscrivere nell'anagrafe tributaria", with the omocodia substitutions of
// https://www.agenziaentrate.gov.it/portale/web/guest/schede/istanze/richiesta-ts_cf/informazioni-codificazione-pf
// (summary: https://it.wikipedia.org/wiki/Codice_fiscale): three letters of surname and three of name, two year
// digits, a month letter, two day digits (plus 40 for women), a cadastral code of one letter and three digits, and
// a check letter. In a code made unique by omocodia, digits are replaced by L M N P Q R S T U V.
// Input handling (from the recorded verdicts): spaces and hyphens are separators, case is ignored and surrounding
// white space is too.

use super::iva;
use crate::prelude::*;

/// The letters, in the order of their check values.
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// The month letters, January to December.
const MONTHS: &str = "ABCDEHLMPRST";
/// The letters that stand for the digits 0 to 9 under omocodia.
const OMOCODIA: &str = "LMNPQRSTUV";
/// The value of the characters in odd positions (1st, 3rd, ...), for 0-9 and A-Z alike, from the decree's table.
const ODD_VALUES: [i64; 26] =
    [1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18, 20, 11, 3, 6, 8, 12, 14, 16, 10, 22, 25, 24, 23];
/// The positions (0-based) that hold digits, possibly replaced under omocodia.
const DIGIT_POSITIONS: [usize; 7] = [6, 7, 9, 10, 12, 13, 14];

/// The digit at a numeric position, undoing an omocodia substitution.
fn numeric(c: char) -> Result<i64> {
    if c.is_ascii_digit() {
        digit_value(c)
    } else {
        index_in(OMOCODIA, c).map_err(|_| Invalid::Number)
    }
}

/// The value of a character in the check computation: its index among 0-9 or A-Z.
fn index(c: char) -> Result<i64> {
    match c {
        '0'..='9' => digit_value(c),
        'A'..='Z' => index_in(LETTERS, c),
        _ => Err(Invalid::Number),
    }
}

/// The check letter of the first 15 characters.
fn check_letter(code: &[char]) -> Result<char> {
    let mut sum = 0;
    for (i, &c) in code.head(15).iter().enumerate() {
        let x = index(c)?;
        // Positions are counted from 1 in the decree: index 0 is an odd position.
        sum += if i % 2 == 0 { ODD_VALUES[usize::try_from(x).map_err(|_| Invalid::Number)?] } else { x };
    }
    Ok(alphabet_char(LETTERS, sum % 26))
}

fn validate_personal(code: &[char]) -> Result<()> {
    for (i, &c) in code.iter().enumerate() {
        let ok = if DIGIT_POSITIONS.contains(&i) {
            c.is_ascii_digit() || OMOCODIA.contains(c)
        } else {
            c.is_ascii_uppercase()
        };
        ensure(ok)?;
    }
    let yy = numeric(code[6])? * 10 + numeric(code[7])?;
    let month = index_in(MONTHS, code[8]).map_err(|_| Invalid::Component)? + 1;
    let mut day = numeric(code[9])? * 10 + numeric(code[10])?;
    if day > 40 {
        day -= 40;
    }
    // The century is not encoded: the date must exist in one of the two candidate centuries.
    ensure_component(is_calendar_date(1900 + yy, month, day) || is_calendar_date(2000 + yy, month, day))?;
    ensure(code[15] == check_letter(code)?)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, " -")));
    match number.len() {
        11 => iva::validate(&number),
        16 => validate_personal(&number),
        _ => Err(Invalid::Number),
    }
}
