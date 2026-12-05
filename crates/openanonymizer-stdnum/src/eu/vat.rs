// SPDX-License-Identifier: BUSL-1.1
//! `eu.vat`: an EU VAT identification number, checked by the validator of the Member State its prefix names.
//!
//! Source: the European Commission's VIES documentation, <https://taxation-customs.ec.europa.eu/vat-identification-numbers_en>
//! and the VIES FAQ (<https://ec.europa.eu/taxation_customs/vies/#/faq>): each number starts with the country code
//! of the Member State that issued it (`EL` for Greece, `XI` for Northern Ireland). Numbers of the One Stop Shop
//! schemes (`EU…`, `IM…`, see `eu::oss`) are also VAT identification numbers. `GR` for Greece is accepted as the
//! fixture records.

use crate::prelude::*;
use crate::{at, be, bg, cy, cz, de, dk, ee, es, eu, fi, fr, gb, gr, hr, hu, ie, it, lt, lu, lv, mt, nl, pl, pt};
use crate::{ro, se, si, sk};

pub(crate) fn validate(v: &[char]) -> Result<()> {
    // The prefix is the first two characters after surrounding white space, in either case; separators are not
    // dropped before it ("S E…" is not Swedish), as the fixture records. The national validator receives the
    // number with its prefix and applies its own separators.
    let number = trim(&to_upper(&clean(v, "")));
    let check: fn(&[char]) -> Result<()> = match number.head(2).text().as_str() {
        "AT" => at::uid::validate,
        "BE" => be::vat::validate,
        "BG" => bg::vat::validate,
        "CY" => cy::vat::validate,
        "CZ" => cz::dic::validate,
        "DE" => de::vat::validate,
        "DK" => dk::cvr::validate,
        "EE" => ee::kmkr::validate,
        "EL" | "GR" => gr::vat::validate,
        "ES" => es::nif::validate,
        "EU" | "IM" => eu::oss::validate,
        "FI" => fi::alv::validate,
        "FR" => fr::tva::validate,
        "HR" => hr::oib::validate,
        "HU" => hu::anum::validate,
        "IE" => ie::vat::validate,
        "IT" => it::iva::validate,
        "LT" => lt::pvm::validate,
        "LU" => lu::tva::validate,
        "LV" => lv::pvn::validate,
        "MT" => mt::vat::validate,
        "NL" => nl::btw::validate,
        "PL" => pl::nip::validate,
        "PT" => pt::nif::validate,
        "RO" => ro::cf::validate,
        "SE" => se::vat::validate,
        "SI" => si::ddv::validate,
        "SK" => sk::dph::validate,
        "XI" => gb::vat::validate,
        _ => return Err(Invalid::Component),
    };
    check(&number)
}
