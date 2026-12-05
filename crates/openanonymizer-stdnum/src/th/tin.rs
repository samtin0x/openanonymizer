// SPDX-License-Identifier: BUSL-1.1
//! `th.tin`: the Thai taxpayer identification number, either a personal number (`th.pin`) or a juristic person's
//! registration number (`th.moa`).
//!
//! Source: the Revenue Department (<https://www.rd.go.th/english/21987.html>): individuals use their 13-digit
//! personal identification number, juristic persons their 13-digit registration number.

use crate::prelude::*;
use crate::th::{moa, pin};

pub(crate) fn validate(v: &[char]) -> Result<()> {
    pin::validate(v).or_else(|_| moa::validate(v))
}
