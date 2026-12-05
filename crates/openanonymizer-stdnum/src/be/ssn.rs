// SPDX-License-Identifier: BUSL-1.1
//! `be.ssn`: the Belgian social security identification number (INSZ / NISS): a national register number or a
//! BIS number.
//!
//! Source: <https://nl.wikipedia.org/wiki/Rijksregisternummer>: a person's INSZ is the national register number
//! (`be.nn`), or for someone not in the national register the BIS number (`be.bis`).

use super::{bis, nn};
use crate::prelude::*;
use crate::Date;

pub(crate) fn validate(v: &[char], today: Date) -> Result<()> {
    nn::validate(v, today).or_else(|_| bis::validate(v, today))
}
