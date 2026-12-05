// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! `stdnum.eu.vat`: a European VAT number, checked by the scheme of the member state its prefix names.

use crate::prelude::*;
use crate::{
    at, be, bg, cy, cz, de, dk, ee, es, fi, fr, gb, gr, hr, hu, ie, it, lt, lu, lv, mt, nl, pl, pt, ro, se, si, sk,
};

pub(crate) fn validate(v: &[char]) -> Result<()> {
    let number = trim(&to_upper(&clean(v, "")));
    let cc: String = number.head(2).iter().flat_map(|c| c.to_lowercase()).collect();
    let check = match cc.as_str() {
        "eu" | "im" => super::oss::validate,
        "at" => at::uid::validate,
        "be" => be::vat::validate,
        "bg" => bg::vat::validate,
        "cy" => cy::vat::validate,
        "cz" => cz::dic::validate,
        "de" => de::vat::validate,
        "dk" => dk::cvr::validate,
        "ee" => ee::kmkr::validate,
        "es" => es::nif::validate,
        "fi" => fi::alv::validate,
        "fr" => fr::tva::validate,
        "gr" | "el" => gr::vat::validate,
        "hr" => hr::oib::validate,
        "hu" => hu::anum::validate,
        "ie" => ie::vat::validate,
        "it" => it::iva::validate,
        "lt" => lt::pvm::validate,
        "lu" => lu::tva::validate,
        "lv" => lv::pvn::validate,
        "mt" => mt::vat::validate,
        "nl" => nl::btw::validate,
        "pl" => pl::nip::validate,
        "pt" => pt::nif::validate,
        "ro" => ro::cf::validate,
        "se" => se::vat::validate,
        "si" => si::ddv::validate,
        "sk" => sk::dph::validate,
        "xi" => gb::vat::validate,
        _ => return Err(Invalid::Component),
    };
    check(&number)
}
