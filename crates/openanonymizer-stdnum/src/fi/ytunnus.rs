// SPDX-License-Identifier: BUSL-1.1
//! `fi.ytunnus`: the Finnish business identity code (Y-tunnus), seven digits, a hyphen and a check digit.
//!
//! Source: the Finnish Business Information System, <https://www.ytj.fi/en/index/businessid.html> (format
//! `1234567-8`). The Finnish VAT number (`fi.alv`) is the same code with an optional `FI` prefix, and the fixture
//! records the same verdicts for both (hyphen and spaces dropped, the modulo-11 check digit with weights
//! 7, 9, 10, 5, 8, 4, 2), so this scheme is that validator.

pub(crate) use super::alv::validate;
