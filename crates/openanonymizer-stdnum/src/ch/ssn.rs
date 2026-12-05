// SPDX-License-Identifier: BUSL-1.1
//! `ch.ssn`: the Swiss social security number (AHV / AVS number, "756.xxxx.xxxx.xx").
//!
//! Source: Bundesamt für Sozialversicherungen, <https://www.bsv.admin.ch/de/ahv-nummer> (13 digits starting with
//! the country code 756), and <https://de.wikipedia.org/wiki/Sozialversicherungsnummer> (the last digit is an
//! EAN-13 check digit).
//!
//! Input handling (from the fixture records): spaces and dots are separators and white space around the number
//! is ignored.

use crate::checksum::ean;
use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " ."));
    ensure(is_digits(&number) && number.len() == 13 && number.starts_with_str("756"))?;
    ean::validate(&number).map(|_| ())
}
