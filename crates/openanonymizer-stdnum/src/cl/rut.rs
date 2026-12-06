// SPDX-License-Identifier: BUSL-1.1
//! `cl.rut`: the Chilean national tax number (RUT / RUN, Rol Único Tributario).
//!
//! Source: <https://es.wikipedia.org/wiki/Rol_%C3%9Anico_Tributario> (Servicio de Impuestos Internos): the digits
//! of the body, read from the right, are weighted 2 3 4 5 6 7 2 3 ...; the check is 11 minus the sum modulo 11,
//! where 11 gives 0 and 10 gives K.
//!
//! Input handling (from the fixture records): spaces, hyphens and dots are separators, a leading "CL" is dropped,
//! and the body has seven or eight digits. A lower-case k is read as K (the fixture has no lower-case example).

use crate::prelude::*;

fn check_char(body: &[char]) -> Result<char> {
    let mut sum = 0;
    for (i, &c) in body.iter().rev().enumerate() {
        sum += (2 + i64::try_from(i % 6).map_err(|_| Invalid::Malformed)?) * digit_value(c)?;
    }
    Ok(alphabet_char("0123456789K", (11 - sum % 11) % 11))
}

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let mut number = to_upper(&trim(&clean(v, " -.")));
    if number.starts_with_str("CL") {
        number.drain(..2);
    }
    ensure(matches!(number.len(), 8 | 9))?;
    let body = number.drop_last(1);
    ensure(is_digits(body))?;
    ensure(check_char(body)? == number.last_char()?)
}
