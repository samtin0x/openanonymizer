//! Bare digit strings: the identifier types an unseparated number of a given length can be.

use crate::detectors::identity::registry::dates::{cz_date, dmy6, epoch_ms, number_at, ymd6, ymd8, Clock, Stamp};
use crate::detectors::identity::registry::Tier;
use openanonymizer_stdnum::{custom as validators, Date, Scheme};

#[derive(Debug)]
pub struct BareSpec {
    pub typ: &'static str,
    pub tier: Tier,
    pub stamp: Stamp,
}

macro_rules! b {
    ($t:expr) => {
        BareSpec { typ: $t, tier: Tier::Weak, stamp: Stamp::None }
    };
    ($t:expr, $tier:expr) => {
        BareSpec { typ: $t, tier: $tier, stamp: Stamp::None }
    };
    ($t:expr, $tier:expr, $s:expr) => {
        BareSpec { typ: $t, tier: $tier, stamp: $s }
    };
}

/// The layouts an unseparated `n`-digit value can have, in order: the first spec of the highest tier wins.
#[must_use]
pub fn bare(n: usize) -> &'static [BareSpec] {
    static B8: [BareSpec; 1] = [b!("TW_UBN")];
    static B9: [BareSpec; 7] =
        [b!("NL_BSN"), b!("IL_ID"), b!("PT_NIF"), b!("FR_SIREN"), b!("NO_ORGNR"), b!("CA_SIN"), b!("HU_TAJ")];
    static B10: [BareSpec; 7] = [
        b!("SE_PERSONNUMMER"),
        b!("CZ_RODNE_CISLO"),
        b!("RU_INN"),
        b!("BG_EGN"),
        b!("AT_SOCIAL_SECURITY"),
        b!("HU_TAX_ID"),
        b!("SA_NATIONAL_ID"),
    ];
    static B11: [BareSpec; 10] = [
        b!("BR_CPF", Tier::Strong),
        b!("NO_FODSELSNUMMER", Tier::Strong),
        b!("TR_TCKN"),
        b!("PL_PESEL", Tier::Medium, Stamp::Pesel),
        b!("DE_STEUER_ID"),
        b!("IT_PARTITA_IVA"),
        b!("EE_LT_PERSONAL_CODE", Tier::Medium, Stamp::BirthEe),
        b!("BE_NATIONAL_NUMBER", Tier::Medium, Stamp::BirthBe),
        b!("GR_AMKA"),
        b!("LV_PERSONAS_KODS", Tier::Weak, Stamp::Lv),
    ];
    static B12: [BareSpec; 4] =
        [b!("RU_INN", Tier::Strong), b!("SE_PERSONNUMMER"), b!("IN_AADHAAR"), b!("JP_MY_NUMBER")];
    static B13: [BareSpec; 6] = [
        b!("KR_RRN", Tier::Medium, Stamp::Kr),
        b!("RO_CNP", Tier::Medium, Stamp::BirthRo),
        b!("SI_EMSO", Tier::Medium, Stamp::BirthSi),
        b!("YU_JMBG", Tier::Medium, Stamp::BirthSi),
        b!("TH_PIN"),
        b!("JP_CORPORATE_NUMBER"),
    ];
    static B14: [BareSpec; 2] = [b!("BR_CNPJ", Tier::Strong), b!("FR_SIRET")];
    static B15: [BareSpec; 1] = [b!("FR_NIR", Tier::Strong)];
    match n {
        8 => &B8,
        9 => &B9,
        10 => &B10,
        11 => &B11,
        12 => &B12,
        13 => &B13,
        14 => &B14,
        15 => &B15,
        _ => &[],
    }
}

/// Whether the unseparated digit string `v` passes the check of the bare layout `typ` of length `len`.
///
/// # Panics
/// If [`bare`] lists a layout this function has no check for.
#[must_use]
pub fn bare_validate(len: usize, typ: &str, v: &str, today: Date) -> bool {
    let region_in = |range: std::ops::RangeInclusive<i64>| number_at(v, 7..9).is_some_and(|r| range.contains(&r));
    match (len, typ) {
        (8, "TW_UBN") => Scheme::TwUbn.is_valid_on(v, today),
        (9, "NL_BSN") => Scheme::NlBsn.is_valid_on(v, today),
        (9, "IL_ID") => Scheme::IlIdnr.is_valid_on(v, today),
        (9, "PT_NIF") => Scheme::PtNif.is_valid_on(v, today),
        (9, "FR_SIREN") => Scheme::FrSiren.is_valid_on(v, today),
        (9, "NO_ORGNR") => Scheme::NoOrgnr.is_valid_on(v, today),
        (9, "CA_SIN") => Scheme::CaSin.is_valid_on(v, today),
        (9, "HU_TAJ") => validators::hu_taj(v),
        (10, "SE_PERSONNUMMER") => ymd6(v) && validators::luhn(v),
        (10, "CZ_RODNE_CISLO") => cz_date(v) && Scheme::CzRc.is_valid_on(v, today),
        (10 | 12, "RU_INN") => Scheme::RuInn.is_valid_on(v, today),
        (10, "BG_EGN") => Scheme::BgEgn.is_valid_on(v, today),
        (10, "AT_SOCIAL_SECURITY") => dmy6(from_char(v, 4)) && Scheme::AtVnr.is_valid_on(v, today),
        (10, "HU_TAX_ID") => validators::hu_tax_id(v),
        (10, "SA_NATIONAL_ID") => validators::sa_national_id(v),
        (11, "BR_CPF") => Scheme::BrCpf.is_valid_on(v, today),
        (11, "NO_FODSELSNUMMER") => Scheme::NoFodselsnummer.is_valid_on(v, today),
        (11, "TR_TCKN") => Scheme::TrTckimlik.is_valid_on(v, today),
        (11, "PL_PESEL") => Scheme::PlPesel.is_valid_on(v, today),
        (11, "DE_STEUER_ID") => Scheme::DeIdnr.is_valid_on(v, today),
        (11, "IT_PARTITA_IVA") => Scheme::ItIva.is_valid_on(v, today),
        (11, "EE_LT_PERSONAL_CODE") => Scheme::EeIk.is_valid_on(v, today),
        (11, "BE_NATIONAL_NUMBER") => Scheme::BeNn.is_valid_on(v, today),
        (11, "GR_AMKA") => dmy6(v) && Scheme::GrAmka.is_valid_on(v, today),
        (11, "LV_PERSONAS_KODS") => (v.starts_with("32") || dmy6(v)) && Scheme::LvPvn.is_valid_on(v, today),
        (12, "SE_PERSONNUMMER") => ymd8(before_char(v, 8)) && validators::luhn(from_char(v, 2)),
        (12, "IN_AADHAAR") => v.chars().next().is_some_and(|c| c >= '2') && Scheme::InAadhaar.is_valid_on(v, today),
        (12, "JP_MY_NUMBER") => validators::jp_my_number(v),
        (13, "KR_RRN") => {
            ymd6(v) && v.chars().nth(6).is_some_and(|c| "12345678".contains(c)) && Scheme::KrRrn.is_valid_on(v, today)
        }
        (13, "RO_CNP") => Scheme::RoCnp.is_valid_on(v, today),
        (13, "SI_EMSO") => region_in(50..=59) && Scheme::SiEmso.is_valid_on(v, today),
        (13, "YU_JMBG") => !region_in(50..=59) && Scheme::SiEmso.is_valid_on(v, today),
        (13, "TH_PIN") => {
            v.chars().next().is_some_and(|c| "12345678".contains(c))
                && !Scheme::Ean.is_valid_on(v, today)
                && Scheme::ThPin.is_valid_on(v, today)
        }
        (13, "JP_CORPORATE_NUMBER") => Scheme::JpCn.is_valid_on(v, today),
        (14, "BR_CNPJ") => Scheme::BrCnpj.is_valid_on(v, today),
        (14, "FR_SIRET") => Scheme::FrSiret.is_valid_on(v, today),
        (15, "FR_NIR") => Scheme::FrNir.is_valid_on(v, today),
        _ => panic!("no bare validator {len} {typ}"),
    }
}

/// `s` from its `k`-th character on, counted in code points: a digit string may hold digits of any script.
fn from_char(s: &str, k: usize) -> &str {
    s.char_indices().nth(k).map_or("", |(b, _)| &s[b..])
}

/// The first `k` characters of `s`, counted in code points.
fn before_char(s: &str, k: usize) -> &str {
    s.char_indices().nth(k).map_or(s, |(b, _)| &s[..b])
}

/// The registry layout an unseparated digit string matches best, and whether it carries a date stamp.
#[must_use]
pub fn bare_match(v: &str, clock: &Clock) -> Option<(&'static BareSpec, bool)> {
    let n = v.chars().count();
    let mut best: Option<&'static BareSpec> = None;
    for spec in bare(n) {
        if best.is_none_or(|b| spec.tier > b.tier) && bare_validate(n, spec.typ, v, clock.today) {
            best = Some(spec);
        }
    }
    let best = best?;
    Some((best, epoch_ms(v) || best.stamp != Stamp::None && clock.stamp(best.stamp, v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_of_other_scripts_are_sliced_by_code_point() {
        // U+19D0 (New Tai Lue zero) is three bytes long: byte offsets 4 and 8 fall inside it
        let today: Date = (2026, 1, 1);
        assert!(!bare_validate(12, "SE_PERSONNUMMER", "000000\u{19d0}00000", today));
        assert!(!bare_validate(10, "AT_SOCIAL_SECURITY", "000\u{19d0}000000", today));
        assert_eq!(from_char("ab\u{19d0}cd", 3), "cd");
        assert_eq!(before_char("ab\u{19d0}cd", 3), "ab\u{19d0}");
        assert_eq!(from_char("ab", 5), "");
        assert_eq!(before_char("ab", 5), "ab");
    }
}
