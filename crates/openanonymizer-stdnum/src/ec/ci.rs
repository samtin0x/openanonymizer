// SPDX-License-Identifier: BUSL-1.1
//! `ec.ci`: the Ecuadorian identity card number (cédula de identidad), 10 digits.
//!
//! Source: the OECD summary of Ecuador's TIN, from the Registro Civil and the SRI
//! (<https://www.oecd.org/tax/automatic-exchange/crs-implementation-and-assistance/tax-identification-numbers/Ecuador-TIN.pdf>)
//! and <https://es.wikipedia.org/wiki/C%C3%A9dula_de_identidad_(Ecuador)>: two digits of the issuing province,
//! a third digit of 0 to 6 (0 to 5 is the usual rule, but the Registro Civil does not restrict it and
//! cédulas with a 6 are in use: <https://www.jybaro.com/blog/cedula-de-identidad-ecuatoriana/>), six serial
//! digits and a check digit computed with the coefficients 2, 1, 2, 1, ... (a product above 9 loses 9), the check digit taking the sum up to a multiple of 10.

use crate::prelude::*;

/// The first two digits name a province: 01 to 24, or 30 (Ecuadorians registered abroad). Code 50 is also
/// accepted, as the fixture records it.
pub(crate) fn province_ok(n: &[char]) -> bool {
    let code = n.head(2);
    code.len() == 2
        && code.iter().all(char::is_ascii_digit)
        && code.parse_i64().is_ok_and(|p| (1..=24).contains(&p) || p == 30 || p == 50)
}

/// The modulo-10 check digit of the first nine digits.
pub(crate) fn check_digit(number: &[char]) -> Result<i64> {
    let mut sum = 0;
    for (i, &c) in number.head(9).iter().enumerate() {
        let p = digit_value(c)? * if i % 2 == 0 { 2 } else { 1 };
        sum += if p > 9 { p - 9 } else { p };
    }
    Ok((10 - sum % 10) % 10)
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Spaces and hyphens between digit groups are dropped (fixture).
    let number = trim(&clean(v, " -"));
    ensure(is_digits(&number))?;
    ensure(number.len() == 10)?;
    ensure_component(province_ok(&number))?;
    ensure_component(number[2] <= '6')?;
    ensure(is_digit_of(number[9], check_digit(&number)?))
}
