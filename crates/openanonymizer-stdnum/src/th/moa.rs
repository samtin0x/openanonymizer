// SPDX-License-Identifier: BUSL-1.1
//! `th.moa`: the Thai juristic person registration number of the Ministry of Commerce, 13 digits starting with 0.
//!
//! Source: the Revenue Department's taxpayer identification (<https://www.rd.go.th/english/21987.html>; since 2012
//! the 13-digit registration number of a juristic person is its tax number) and the 13-digit identification scheme
//! it shares with the personal number (<https://en.wikipedia.org/wiki/Thai_identity_card>: category 0 for numbers
//! not issued to Thai nationals), with the same check digit as `th.pin`.
//! Input handling inferred from the recorded verdicts, as for `th.pin`.

use crate::prelude::*;
use crate::th::pin;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = pin::checked_digits(v)?;
    ensure_component(number[0] == '0')
}
