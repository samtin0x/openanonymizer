//! The separated national layouts (`[[layout]]` of `rules/registry.toml`): one pattern, validator and shape check
//! per identifier type.

use crate::detectors::identity::registry::dates::{
    cz_date, dmy6, is_day_of_month, no_date, number_at, ymd6, ymd8, Stamp,
};
use crate::detectors::identity::registry::Tier;
use crate::matching::{RuleSpec, Rx};
use crate::rules;
use crate::text::chars::parse_decimal;
use openanonymizer_stdnum::{custom as validators, Date, Scheme};
use std::sync::LazyLock;

#[derive(Debug)]
pub struct IdSpec {
    pub typ: String,
    pub rx: Rx,
    pub tier: Tier,
    pub shape_tier: Tier,
    pub has_shape: bool,
    pub stamp: Stamp,
    pub shape_type: Option<String>,
}

/// Whether the compacted value `v` (written `raw`) passes the check of the registry layout `typ`.
///
/// # Panics
/// If the registry rule file names a layout this function has no check for, which the rule-file tests rule out.
#[must_use]
pub fn spec_validate(typ: &str, v: &str, raw: &str, today: Date) -> bool {
    match typ {
        "IT_CODICE_FISCALE" => Scheme::ItCodicefiscale.is_valid_on(v, today),
        "IN_PAN" => Scheme::InPan.is_valid_on(v, today),
        "CN_USCC" => Scheme::CnUscc.is_valid_on(v, today),
        "TW_NATIONAL_ID" => validators::tw_national_id(v),
        "DE_PERSONALAUSWEIS" => validators::de_ausweis(v),
        "PT_CARTAO_CIDADAO" => Scheme::PtCc.is_valid_on(v, today),
        "BR_CPF" => Scheme::BrCpf.is_valid_on(v, today),
        "BR_CNPJ" => Scheme::BrCnpj.is_valid_on(v, today),
        "FI_HETU" => Scheme::FiHetu.is_valid_on(&raw.to_uppercase(), today),
        "FI_YTUNNUS" => Scheme::FiYtunnus.is_valid_on(v, today),
        "KR_RRN" => Scheme::KrRrn.is_valid_on(v, today),
        "KR_BRN" => Scheme::KrBrn.is_valid_on(v, today),
        "SE_PERSONNUMMER" => {
            if v.chars().count() == 12 {
                ymd8(&v[..8]) && validators::luhn(&v[2..])
            } else {
                Scheme::SePersonnummer.is_valid_on(raw, today)
            }
        }
        "CZ_RODNE_CISLO" => Scheme::CzRc.is_valid_on(v, today),
        "HU_SZEMELYI_AZONOSITO" => false,
        "NO_FODSELSNUMMER" => Scheme::NoFodselsnummer.is_valid_on(v, today),
        "TH_PIN" => Scheme::ThPin.is_valid_on(v, today),
        "RU_SNILS" => validators::snils(v),
        "FR_NIR" => Scheme::FrNir.is_valid_on(v, today),
        "CN_RIC" => Scheme::CnRic.is_valid_on(v, today),
        "IN_AADHAAR" => Scheme::InAadhaar.is_valid_on(v, today),
        "JP_MY_NUMBER" => validators::jp_my_number(v),
        "CA_SIN" => Scheme::CaSin.is_valid_on(v, today),
        "CH_AHV" => Scheme::ChSsn.is_valid_on(v, today),
        "CH_UID" => Scheme::ChUid.is_valid_on(v, today),
        "LV_PERSONAS_KODS" => Scheme::LvPvn.is_valid_on(v, today),
        "BE_NATIONAL_NUMBER" => Scheme::BeNn.is_valid_on(v, today),
        "PL_NIP" => Scheme::PlNip.is_valid_on(v, today),
        "PL_ID_CARD" => validators::pl_id_card(v),
        "UK_NINO" => validators::gb_nino(v),
        "IE_PPS" => Scheme::IePps.is_valid_on(v, today),
        other => panic!("no validator for registry spec {other}"),
    }
}

/// Whether `v` has the exact shape of the registry layout `typ` (for layouts with `has_shape` only).
///
/// # Panics
/// If called for a layout without a shape check, which the registry's `has_shape` flag rules out.
#[must_use]
pub fn spec_shape(typ: &str, v: &str) -> bool {
    match typ {
        "IT_CODICE_FISCALE" => {
            let day = validators::cf_digits(&v.chars().skip(9).take(2).collect::<String>());
            let d = parse_decimal(&day).unwrap_or(-1);
            (1..=31).contains(&d) || (41..=71).contains(&d)
        }
        "IN_PAN" | "TW_NATIONAL_ID" | "PT_CARTAO_CIDADAO" | "BR_CPF" | "BR_CNPJ" | "TH_PIN" | "RU_SNILS" | "CH_AHV"
        | "CH_UID" => true,
        "FI_HETU" => dmy6(v),
        "KR_RRN" => ymd6(v) && v.chars().nth(6).is_some_and(|c| "12345678".contains(c)),
        "SE_PERSONNUMMER" => v.chars().count() == 10 && (ymd6(v) || dmy6(v)),
        "CZ_RODNE_CISLO" => cz_date(v),
        "HU_SZEMELYI_AZONOSITO" => ymd6(&v.chars().skip(1).take(6).collect::<String>()),
        "NO_FODSELSNUMMER" => no_date(v),
        "FR_NIR" => number_at(v, 3..5).is_some_and(|month| (1..=12).contains(&month)),
        "CN_RIC" => ymd8(&v.chars().skip(6).take(8).collect::<String>()),
        "LV_PERSONAS_KODS" => v.starts_with("32") || dmy6(v),
        "BE_NATIONAL_NUMBER" => {
            is_day_of_month(number_at(v, 4..6), number_at(v, 2..4))
                || v.chars().skip(2).take(2).collect::<String>() == "00"
        }
        other => panic!("no shape for registry spec {other}"),
    }
}

fn stamp_of(typ: &str) -> Stamp {
    match typ {
        "KR_RRN" => Stamp::Kr,
        "SE_PERSONNUMMER" => Stamp::Nordic,
        "CZ_RODNE_CISLO" => Stamp::Cz,
        "HU_SZEMELYI_AZONOSITO" => Stamp::Hu,
        "LV_PERSONAS_KODS" => Stamp::Lv,
        _ => Stamp::None,
    }
}

/// One `[[layout]]` entry of the rule file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    #[serde(rename = "type")]
    typ: String,
    tier: Tier,
    shape_tier: Tier,
    shape: bool,
    stamp: bool,
    shape_type: Option<String>,
    rule: RuleSpec,
}

pub static SPECS: LazyLock<Vec<IdSpec>> = LazyLock::new(|| {
    let layouts: Vec<Layout> = rules::file("registry").table["layout"]
        .clone()
        .try_into()
        .unwrap_or_else(|e| panic!("registry.toml [[layout]]: {e}"));
    layouts
        .into_iter()
        .map(|l| IdSpec {
            rx: crate::observe::in_family("registry layouts", || Rx::from_spec(&l.rule)),
            tier: l.tier,
            shape_tier: l.shape_tier,
            has_shape: l.shape,
            stamp: if l.stamp { stamp_of(&l.typ) } else { Stamp::None },
            shape_type: l.shape_type,
            typ: l.typ,
        })
        .collect()
});
