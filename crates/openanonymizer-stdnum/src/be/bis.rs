// SPDX-License-Identifier: BUSL-1.1
//! `be.bis`: the Belgian BIS number, the social security number of people not in the national register.
//!
//! Source: <https://nl.wikipedia.org/wiki/Rijksregisternummer> (section on the BIS number of the Kruispuntbank van
//! de Sociale Zekerheid): the layout and check digits of the national register number (`be.nn`), with 20 added to
//! the birth month when the sex is not known and 40 when it is.
//!
//! Input handling: as `be.nn` (from the fixture records).

use super::nn;
use crate::prelude::*;
use crate::Date;

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    let number = nn::compact(v);
    ensure(is_digits(&number))?;
    let parts = nn::birth_date_parts(&number, today)?;
    let month = number.span(2, 4).parse_i64()?;
    ensure_component((20..=32).contains(&month) || (40..=52).contains(&month))?;
    nn::check_date(parts)
}
