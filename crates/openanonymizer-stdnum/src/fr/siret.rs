// SPDX-License-Identifier: BUSL-1.1
//! `fr.siret`: the French establishment identifier (SIRET), the 9-digit SIREN followed by a 5-digit NIC.
//
// Specification: INSEE's SIRENE register. The SIREN and the whole SIRET each carry a Luhn check digit. La Poste's
// establishments, all under SIREN 356000000, use another rule: the sum of the 14 digits is a multiple of 5 (its
// head office, 356 000 000 00048, is the one La Poste SIRET that satisfies the Luhn formula instead).
// Source: https://fr.wikipedia.org/wiki/Syst%C3%A8me_d%27identification_du_r%C3%A9pertoire_des_%C3%A9tablissements

use crate::checksum::luhn;
use crate::prelude::*;

const LA_POSTE: &str = "356000000";

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // Input handling inferred from the recorded verdicts: spaces and dots separate groups; ASCII (or full-width)
    // digits only.
    let number = trim(&clean(v, " ."));
    ensure(number.len() == 14 && number.iter().all(char::is_ascii_digit))?;
    if number.starts_with_str(LA_POSTE) && !number.is("35600000000048") {
        let sum = number.iter().map(|&c| digit_value(c)).sum::<Result<i64>>()?;
        return ensure(sum % 5 == 0);
    }
    luhn::validate(number.head(9))?;
    luhn::validate(&number).map(|_| ())
}
