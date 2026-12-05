// SPDX-License-Identifier: BUSL-1.1
//! `kr.brn`: the South Korean business registration number (사업자등록번호), 10 digits.
//
// Source: National Tax Service structure under the Value-Added Tax Act art. 8, as described in
// https://www.taxwatch.co.kr/article/tax/2021/06/03/0002 : a three-digit tax office code (offices are numbered
// from 101), a two-digit taxpayer type code (01 upwards), a four-digit serial number and a final verification
// digit.
// Behaviour matched from the recorded verdicts: the verification digit is not checked (values with any last digit
// are accepted), a tax office code below 101, a type code 00 and a serial 0000 are rejected; spaces and hyphens
// are separators and surrounding white space is ignored.

use crate::prelude::*;

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&clean(v, " -"));
    ensure(number.len() == 10 && is_digits(&number))?;
    ensure_component(number.head(3).parse_i64()? >= 101)?;
    ensure_component(!number.span(3, 5).is("00"))?;
    ensure_component(!number.span(5, 9).is("0000"))
}
