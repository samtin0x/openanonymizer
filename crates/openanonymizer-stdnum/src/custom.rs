//! Validators python-stdnum lacks, and the table of identifier acronyms. An input their arithmetic cannot handle
//! (such as a superscript digit, which is a digit but has no decimal value) is invalid.

use crate::prelude::*;
use crate::{Date, Scheme as S};

fn luhn_ok(v: &[char]) -> bool {
    crate::checksum::luhn::validate(v).is_ok()
}

/// Digits only, with a valid Luhn check digit.
#[must_use]
pub fn luhn(d: &str) -> bool {
    let v = to_chars(d);
    all_digits(&v) && luhn_ok(&v)
}

/// A payment card number: the issuer prefix and length of a major card scheme, then the Luhn check.
#[must_use]
pub fn card(d: &str) -> bool {
    card_layout(d) && luhn_ok(&to_chars(d))
}

fn int_of(v: &[char]) -> Option<i64> {
    parse_integer(v).ok().and_then(|x| i64::try_from(x).ok())
}

/// The issuer prefix (IIN range) and length of a major card scheme, without the Luhn check.
#[must_use]
#[allow(clippy::unreadable_literal, reason = "issuer prefixes are written as printed, without digit groups")]
pub fn card_layout(d: &str) -> bool {
    let v = to_chars(d);
    let n = v.len();
    if !all_digits(&v) || !(13..=19).contains(&n) {
        return false;
    }
    let (Some(p2), Some(p3), Some(p4), Some(p6)) = (int_of(&v[..2]), int_of(&v[..3]), int_of(&v[..4]), int_of(&v[..6]))
    else {
        return false; // a digit that is not decimal, such as '²'
    };
    (v[0] == '4' && [13, 16, 19].contains(&n))
        || (((51..=55).contains(&p2) || (2221..=2720).contains(&p4)) && n == 16)
        || ((p2 == 34 || p2 == 37) && n == 15)
        || ((p4 == 6011 || p2 == 65 || (644..=649).contains(&p3) || (622126..=622925).contains(&p6))
            && (16..=19).contains(&n))
        || (((300..=305).contains(&p3) || [36, 38, 39].contains(&p2)) && (14..=19).contains(&n))
        || ((3528..=3589).contains(&p4) && (16..=19).contains(&n))
        || (p2 == 62 && (16..=19).contains(&n))
        || ((p2 == 50 || (56..=69).contains(&p2)) && (12..=19).contains(&n))
        || ((2200..=2204).contains(&p4) && (16..=19).contains(&n))
}

/// Spanish Social Security number.
#[must_use]
pub fn nss_es(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 12 || !all_digits(&v) {
        return false;
    }
    let (Some(prov), Some(num), Some(ctl), Some(ten)) =
        (int_of(&v[..2]), int_of(&v[2..10]), int_of(&v[10..]), int_of(&v[..10]))
    else {
        return false;
    };
    if !((1..=53).contains(&prov) || prov == 66) {
        return false;
    }
    let base = if num < 10_000_000 { prov * 10_000_000 + num } else { ten };
    base % 97 == ctl
}

/// An IBAN, without the national check of its country.
#[must_use]
pub fn iban(s: &str) -> bool {
    crate::iban::validate(&to_chars(s), false).is_ok()
}

/// A Spanish foreigner number: a NIE (X, Y or Z first), or a NIF that starts with K, L or M.
#[must_use]
pub fn nie(s: &str) -> bool {
    let v = to_chars(s);
    match v.first() {
        Some('X' | 'Y' | 'Z') => crate::es::nie::validate(&v).is_ok(),
        Some('K' | 'L' | 'M') => crate::es::nif::validate(&v).is_ok(),
        _ => false,
    }
}

/// A Mexican RFC, check digit included.
#[must_use]
pub fn rfc(s: &str) -> bool {
    crate::mx::rfc::validate(&to_chars(s)).is_ok()
}

/// A Russian SNILS: 9 digits and 2 check digits (mod 101).
#[must_use]
pub fn snils(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 11 || !all_digits(&v) {
        return false;
    }
    let Some(body) = int_of(&v[..9]) else { return false };
    if body <= 1_001_998 {
        return false;
    }
    let mut s = 0;
    for (c, w) in v[..9].iter().zip((1..=9).rev()) {
        let Ok(x) = digit_value(*c) else { return false };
        s += x * w;
    }
    int_of(&v[9..]) == Some(s % 101 % 100)
}

const TW_LETTERS: &str = "ABCDEFGHJKLMNPQRSTUVXYWZIO";

/// Taiwan national ID.
#[must_use]
pub fn tw_national_id(s: &str) -> bool {
    let v = to_chars(s);
    if v.len() != 10 {
        return false;
    }
    let Some(pos) = TW_LETTERS.chars().position(|c| c == v[0]).and_then(|p| i64::try_from(p).ok()) else {
        return false;
    };
    if !"1289".contains(v[1]) || !all_digits(&v[1..]) {
        return false;
    }
    let n = pos + 10;
    let mut total = n / 10 + (n % 10) * 9;
    for (c, w) in v[1..9].iter().zip((1..=8).rev()) {
        let Ok(x) = digit_value(*c) else { return false };
        total += x * w;
    }
    let Ok(last) = digit_value(v[9]) else { return false };
    (total + last) % 10 == 0
}

/// Japanese Individual Number.
#[must_use]
pub fn jp_my_number(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 12 || !all_digits(&v) {
        return false;
    }
    let mut r = 0;
    for (n, c) in (1i64..).zip(v[..11].iter().rev()) {
        let Ok(x) = digit_value(*c) else { return false };
        r += x * if n <= 6 { n + 1 } else { n - 5 };
    }
    let r = r % 11;
    let Ok(last) = digit_value(v[11]) else { return false };
    last == if r <= 1 { 0 } else { 11 - r }
}

fn icao(c: char) -> Option<i64> {
    match c {
        '0'..='9' => Some(c as i64 - '0' as i64),
        'A'..='Z' => Some(c as i64 - 'A' as i64 + 10),
        _ => None,
    }
}

/// German identity card number (ICAO 9303 check digit).
#[must_use]
pub fn de_ausweis(s: &str) -> bool {
    let v = to_chars(s);
    if v.len() != 10 || !is_digit(v[9]) {
        return false;
    }
    let Some(values) = v.iter().map(|&c| icao(c)).collect::<Option<Vec<i64>>>() else { return false };
    let sum: i64 = values[..9].iter().zip([7, 3, 1].iter().cycle()).map(|(x, w)| x * w).sum();
    digit_value(v[9]).is_ok_and(|x| sum % 10 == x)
}

/// The digits of an Italian codice fiscale with its omocodia letters read back as digits.
#[must_use]
pub fn cf_digits(s: &str) -> String {
    s.chars().map(|c| "LMNPQRSTUV".find(c).and_then(|i| "0123456789".chars().nth(i)).unwrap_or(c)).collect()
}

/// Look-alike letters read as digits (`OoIlSZB` -> `0011528`).
#[must_use]
pub fn deleet(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'O' | 'o' => '0',
            'I' | 'l' => '1',
            'S' => '5',
            'Z' => '2',
            'B' => '8',
            _ => c,
        })
        .collect()
}

/// A Hungarian TAJ number: 9 digits, the last a check digit (weights 3 and 7).
#[must_use]
pub fn hu_taj(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 9 || !all_digits(&v) {
        return false;
    }
    let mut s = 0;
    for (i, c) in v[..8].iter().enumerate() {
        let Ok(x) = digit_value(*c) else { return false };
        s += x * if i % 2 == 0 { 3 } else { 7 };
    }
    digit_value(v[8]).is_ok_and(|x| s % 10 == x)
}

/// An Australian tax file number of a person: 9 digits whose weighted sum (weights 1, 4, 3, 7, 5, 8, 6, 9, 10) is
/// a multiple of 11, the check python-stdnum's `au.tfn` runs. The older 8-digit numbers are left out.
#[must_use]
pub fn au_tfn(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 9 || !all_digits(&v) {
        return false;
    }
    let mut s = 0;
    for (c, w) in v.iter().zip([1, 4, 3, 7, 5, 8, 6, 9, 10]) {
        let Ok(x) = digit_value(*c) else { return false };
        s += x * w;
    }
    s % 11 == 0
}

/// A Hungarian tax ID: 10 digits starting with 8, the last a check digit (mod 11).
#[must_use]
pub fn hu_tax_id(d: &str) -> bool {
    let v = to_chars(d);
    if v.len() != 10 || !all_digits(&v) || v[0] != '8' {
        return false;
    }
    let mut r = 0;
    for (i, c) in (0i64..).zip(v[..9].iter()) {
        let Ok(x) = digit_value(*c) else { return false };
        r += x * (i + 1);
    }
    let r = r % 11;
    r < 10 && digit_value(v[9]).is_ok_and(|x| x == r)
}

/// A Saudi national ID: 10 digits starting with 1 or 2, with a valid Luhn check digit.
#[must_use]
pub fn sa_national_id(d: &str) -> bool {
    let v = to_chars(d);
    v.len() == 10 && (v[0] == '1' || v[0] == '2') && luhn(d)
}

/// A UK National Insurance number: two letters of the allowed prefixes, six digits and a suffix A to D.
#[must_use]
pub fn gb_nino(s: &str) -> bool {
    let v = to_chars(s);
    if v.len() != 9 || !all_digits(&v[2..8]) || !"ABCD".contains(v[8]) {
        return false;
    }
    let (a, b) = (v[0], v[1]);
    let pre = v[..2].text();
    !"DFIQUV".contains(a)
        && !"DFIOQUV".contains(b)
        && is_alphabetic(a)
        && is_alphabetic(b)
        && !["BG", "GB", "KN", "NK", "NT", "TN", "ZZ"].contains(&pre.as_str())
}

/// A Polish identity card number: three letters and six digits, with its check digit.
#[must_use]
pub fn pl_id_card(s: &str) -> bool {
    let v = to_chars(s);
    if v.len() != 9 || !all_alphabetic(&v[..3]) || !all_digits(&v[3..]) || !s.is_ascii() {
        return false;
    }
    let mut vals: Vec<i64> = to_upper(&v[..3]).iter().map(|&c| c as i64 - 55).collect();
    for &c in &v[3..] {
        vals.push(c as i64 - '0' as i64);
    }
    let total: i64 = vals.iter().zip([7, 3, 1, 0, 7, 3, 1, 7, 3].iter()).map(|(v, w)| v * w).sum();
    total % 10 == vals[3]
}

// ---- acronyms ----------------------------------------------------------------------------------------------------

/// The check of an acronym's number: one scheme, or one of the composite checks below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcronymCheck {
    Single(crate::Scheme),
    RsMePib,
    CzSkDic,
    LatamRuc,
    DoRnc,
}

#[derive(Debug, Clone, Copy)]
pub struct AcronymSpec {
    pub lens: &'static [usize],
    pub check: Option<AcronymCheck>,
    pub typ: Option<&'static str>,
}

use AcronymCheck::{CzSkDic, DoRnc, LatamRuc, RsMePib, Single};

const R2_10: &[usize] = &[2, 3, 4, 5, 6, 7, 8, 9, 10];
const R4_12: &[usize] = &[4, 5, 6, 7, 8, 9, 10, 11, 12];
const R6_13: &[usize] = &[6, 7, 8, 9, 10, 11, 12, 13];

/// One row of the acronym table: (keys, lengths, check, type).
type AcronymRow = (&'static [&'static str], &'static [usize], Option<AcronymCheck>, Option<&'static str>);

/// The acronym table: the first row that lists a key holds its lengths, check and type.
static ACRONYM_SPECS: &[AcronymRow] = &[
    (&["nip"], &[10], Some(Single(S::PlNip)), Some("PL_NIP")),
    (&["pesel"], &[11], Some(Single(S::PlPesel)), Some("PL_PESEL")),
    (&["regon"], &[9, 14], Some(Single(S::PlRegon)), Some("PL_REGON")),
    (&["krs"], &[10], None, None),
    (&["oib"], &[11], Some(Single(S::HrOib)), Some("HR_OIB")),
    (&["pib", "пиб"], &[8, 9], Some(RsMePib), Some("RS_PIB")),
    (&["jmbg", "јмбг"], &[13], Some(Single(S::SiEmso)), Some("YU_JMBG")),
    (&["emso"], &[13], Some(Single(S::SiEmso)), Some("SI_EMSO")),
    (&["cnp"], &[13], Some(Single(S::RoCnp)), Some("RO_CNP")),
    (&["cui"], R2_10, Some(Single(S::RoCui)), Some("RO_CUI")),
    (&["αφμ"], &[9], Some(Single(S::GrVat)), Some("GR_AFM")),
    (&["αμκα", "amka"], &[11], Some(Single(S::GrAmka)), Some("GR_AMKA")),
    (&["егн"], &[10], Some(Single(S::BgEgn)), Some("BG_EGN")),
    (&["лнч"], &[10], Some(Single(S::BgPnf)), Some("BG_PNF")),
    (&["еик", "eik", "булстат", "bulstat"], &[9, 13], Some(Single(S::BgVat)), Some("BG_EIK")),
    (&["ico"], &[8], Some(Single(S::CzDic)), Some("CZ_SK_ICO")),
    (&["dic"], &[8, 9, 10], Some(CzSkDic), Some("CZ_SK_DIC")),
    (&["mbo"], &[9], None, None),
    (&["лбо", "lbo"], &[11], None, None),
    (&["mbs"], &[8, 9], None, None),
    (&["bsn"], &[8, 9], Some(Single(S::NlBsn)), Some("NL_BSN")),
    (&["іпн", "рнокпп"], &[10], Some(Single(S::UaRntrc)), Some("UA_RNOKPP")),
    (&["bis"], &[11], Some(Single(S::BeBis)), Some("BE_BIS")),
    (&["insz"], &[11], Some(Single(S::BeSsn)), Some("BE_SSN")),
    (&["icdph"], &[10], Some(Single(S::SkDph)), Some("SK_IC_DPH")),
    (&["kennitala", "kt"], &[10], Some(Single(S::IsKennitala)), Some("IS_KENNITALA")),
    (&["peid"], R4_12, Some(Single(S::LiPeid)), Some("LI_PEID")),
    (&["ak"], &[11], Some(Single(S::LtAsmens)), Some("LT_ASMENS_KODAS")),
    (&["pk"], &[11], Some(Single(S::LvPvn)), Some("LV_PERSONAS_KODS")),
    (&["vkn"], &[10], Some(Single(S::TrVkn)), Some("TR_VKN")),
    (&["nik", "ktp"], &[16], Some(Single(S::IdNik)), Some("ID_NIK")),
    (&["cnic"], &[13], Some(Single(S::PkCnic)), Some("PK_CNIC")),
    (&["mykad"], &[12], Some(Single(S::MyNric)), Some("MY_NRIC")),
    (&["mst"], &[10, 13], Some(Single(S::VnMst)), Some("VN_MST")),
    (&["ird"], &[8, 9], Some(Single(S::NzIrd)), Some("NZ_IRD")),
    (&["phn"], &[10], Some(Single(S::CaBcPhn)), Some("CA_BC_PHN")),
    (&["atin"], &[9], Some(Single(S::UsAtin)), Some("US_ATIN")),
    (&["ruc"], R6_13, Some(LatamRuc), Some("LATAM_RUC")),
    (&["rnc"], &[9, 11], Some(DoRnc), Some("DO_RNC")),
    (&["virtualid", "vid"], &[16], Some(Single(S::InVid)), Some("IN_VID")),
    (&["nuit"], &[9], Some(Single(S::MzNuit)), Some("MZ_NUIT")),
];

/// The acronym table entry of `key`: the digit lengths, the check and the type of a value that passes it.
#[must_use]
pub fn acronym_spec(key: &str) -> Option<AcronymSpec> {
    ACRONYM_SPECS.iter().find(|(keys, ..)| keys.contains(&key)).map(|&(_, lens, check, typ)| AcronymSpec {
        lens,
        check,
        typ,
    })
}

/// Run an acronym's check on `d` (the `is_valid` of its module(s)).
fn run_check(check: AcronymCheck, d: &str, today: Date) -> bool {
    match check {
        Single(s) => s.is_valid_on(d, today),
        RsMePib => {
            if d.chars().count() == 9 {
                S::RsPib.is_valid_on(d, today)
            } else {
                S::MePib.is_valid_on(d, today)
            }
        }
        CzSkDic => S::CzDic.is_valid_on(d, today) || (d.chars().count() == 10 && S::SkDph.is_valid_on(d, today)),
        LatamRuc => [S::EcRuc, S::PeRuc, S::PyRuc].iter().any(|s| s.is_valid_on(d, today)),
        DoRnc => {
            if d.chars().count() == 9 {
                S::DoRnc.is_valid_on(d, today)
            } else {
                S::DoCedula.is_valid_on(d, today)
            }
        }
    }
}

/// Some(true/false) when `key` names a number with a check digit and `digits` passes / fails it
/// (and has the official length); None when the acronym has no table entry or its number has no check digit.
/// `today` matters for `bis` / `insz` (be.bis / be.ssn read the century from the current year).
#[must_use]
pub fn acronym_check_on(key: &str, digits: &str, today: Date) -> Option<bool> {
    let spec = acronym_spec(key)?;
    let check = spec.check?;
    if !spec.lens.contains(&digits.chars().count()) {
        return Some(false);
    }
    Some(run_check(check, digits, today))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn au_tfn_takes_nine_digits_with_the_weighted_check() {
        // synthetic values with a computed check: 1+8+9+28+25+48+42+72+20 = 253 = 23 * 11
        assert!(au_tfn("123456782"));
        assert!(au_tfn("100059740"));
        assert!(!au_tfn("123456783"), "the check fails");
        assert!(!au_tfn("12345678"), "eight digits are not taken");
        assert!(!au_tfn("12345678X"));
        assert!(au_tfn("\u{ff11}23456782"), "a digit of another script is a decimal digit");
    }

    #[test]
    fn emso_and_jmbg_name_their_own_types() {
        assert_eq!(acronym_spec("emso").and_then(|s| s.typ), Some("SI_EMSO"));
        assert_eq!(acronym_spec("jmbg").and_then(|s| s.typ), Some("YU_JMBG"));
        assert_eq!(acronym_spec("vid").and_then(|s| s.typ), Some("IN_VID"));
    }
}
