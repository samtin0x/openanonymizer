//! Checksummed person identifiers: a surrogate of the same layout, its check characters deliberately wrong
//! (invalid) or right (valid). Fields inside the identifier (birth date, sex, region) are drawn at random.
use super::stream::Stream;
use super::{Gen, SurrogateProfile};
use openanonymizer_stdnum::{custom, Date, Scheme};

/// The check of an identifier type: python-stdnum schemes or a custom validator; a value passes when any does.
#[derive(Clone, Copy)]
enum Check {
    Schemes(&'static [Scheme]),
    Custom(fn(&str) -> bool),
}

impl Check {
    fn passes(self, v: &str, today: Date) -> bool {
        match self {
            Check::Schemes(schemes) => schemes.iter().any(|s| s.is_valid_on(v, today)),
            Check::Custom(f) => f(v),
        }
    }
}

/// The person identifiers with a check digit, by engine type.
static PERSON_IDS: &[(&str, Check)] = &[
    ("AU_TFN", Check::Custom(custom::au_tfn)),
    ("BE_NATIONAL_NUMBER", Check::Schemes(&[Scheme::BeNn, Scheme::BeBis])),
    ("BG_EGN", Check::Schemes(&[Scheme::BgEgn])),
    ("BR_CPF", Check::Schemes(&[Scheme::BrCpf])),
    ("CA_SIN", Check::Schemes(&[Scheme::CaSin])),
    ("CH_AHV", Check::Schemes(&[Scheme::ChSsn])),
    ("CL_RUT", Check::Schemes(&[Scheme::ClRut])),
    ("CN_RIC", Check::Schemes(&[Scheme::CnRic])),
    ("CZ_RODNE_CISLO", Check::Schemes(&[Scheme::CzRc])),
    ("DE_PERSONALAUSWEIS", Check::Custom(custom::de_ausweis)),
    ("DE_STEUER_ID", Check::Schemes(&[Scheme::DeIdnr])),
    ("DO_CEDULA", Check::Schemes(&[Scheme::DoCedula])),
    ("EE_LT_PERSONAL_CODE", Check::Schemes(&[Scheme::EeIk, Scheme::LtAsmens])),
    ("ES_DNI", Check::Schemes(&[Scheme::EsDni])),
    ("ES_NIE", Check::Custom(custom::nie)),
    ("ES_NSS", Check::Custom(custom::nss_es)),
    ("FI_HETU", Check::Schemes(&[Scheme::FiHetu])),
    ("FR_NIR", Check::Schemes(&[Scheme::FrNir])),
    ("GR_AMKA", Check::Schemes(&[Scheme::GrAmka])),
    ("HU_TAJ", Check::Custom(custom::hu_taj)),
    ("HU_TAX_ID", Check::Custom(custom::hu_tax_id)),
    ("IE_PPS", Check::Schemes(&[Scheme::IePps])),
    ("IL_ID", Check::Schemes(&[Scheme::IlIdnr])),
    ("IN_AADHAAR", Check::Schemes(&[Scheme::InAadhaar])),
    ("IN_VID", Check::Schemes(&[Scheme::InVid])),
    ("IT_CODICE_FISCALE", Check::Schemes(&[Scheme::ItCodicefiscale])),
    ("JP_MY_NUMBER", Check::Custom(custom::jp_my_number)),
    ("KR_RRN", Check::Schemes(&[Scheme::KrRrn])),
    ("LV_PERSONAS_KODS", Check::Schemes(&[Scheme::LvPvn])),
    ("MX_CURP", Check::Schemes(&[Scheme::MxCurp])),
    ("NL_BSN", Check::Schemes(&[Scheme::NlBsn])),
    ("NO_FODSELSNUMMER", Check::Schemes(&[Scheme::NoFodselsnummer])),
    ("PL_ID_CARD", Check::Custom(custom::pl_id_card)),
    ("PL_PESEL", Check::Schemes(&[Scheme::PlPesel])),
    ("PT_NIF", Check::Schemes(&[Scheme::PtNif])),
    ("RO_CNP", Check::Schemes(&[Scheme::RoCnp])),
    ("RU_SNILS", Check::Custom(custom::snils)),
    ("SA_NATIONAL_ID", Check::Custom(custom::sa_national_id)),
    ("SE_PERSONNUMMER", Check::Schemes(&[Scheme::SePersonnummer])),
    ("SI_EMSO", Check::Schemes(&[Scheme::SiEmso])),
    ("TH_PIN", Check::Schemes(&[Scheme::ThPin])),
    ("TR_TCKN", Check::Schemes(&[Scheme::TrTckimlik])),
    ("TW_NATIONAL_ID", Check::Custom(custom::tw_national_id)),
    ("UK_NHS", Check::Schemes(&[Scheme::GbNhs])),
    ("YU_JMBG", Check::Schemes(&[Scheme::SiEmso])),
];

/// The leading characters a type writes the same for everyone, kept as they are: the Swiss AHV number's 756.
fn fixed_prefix(kind: &str) -> usize {
    match kind {
        "CH_AHV" => 3,
        _ => 0,
    }
}

/// Bodies drawn before giving up on a valid identifier.
const BODIES: usize = 64;

/// The engine types this module makes surrogates for.
pub(crate) fn types() -> impl Iterator<Item = &'static str> {
    PERSON_IDS.iter().map(|&(t, _)| t)
}

fn check_of(kind: &str) -> Option<Check> {
    PERSON_IDS.iter().find(|&&(t, _)| t == kind).map(|&(_, c)| c)
}

/// Whether `value` passes the check of identifier type `kind` on `today` (None for a type without one).
#[cfg(test)]
pub(crate) fn is_valid(kind: &str, value: &str, today: Date) -> Option<bool> {
    check_of(kind).map(|c| c.passes(value, today))
}

/// A surrogate identifier in the form of `value`. A value that fails its own check (a check this engine reads
/// differently from the detector, or a labelled value with a typo) gets the same layout failing the check too, in
/// either profile. Invalid falls back to a body that fails for more than its check characters only on the last
/// attempt.
pub(crate) fn generate(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let check = check_of(g.family)?;
    let fixed = value.char_indices().nth(fixed_prefix(g.family)).map_or(value.len(), |(i, _)| i);
    let (head, tail) = value.split_at(fixed);
    let class = leading_class(g.family, value);
    let body = |s: &mut Stream<'_>| {
        let drawn = format!("{head}{}", redraw(tail, s));
        match class {
            Some(letters) => format!("{}{}", char::from(*s.pick(letters)), &drawn[1..]),
            None => drawn,
        }
    };
    let failing = |s: &mut Stream<'_>| (0..BODIES).map(|_| body(s)).find(|c| !check.passes(c, g.today));
    if !check.passes(value, g.today) {
        return failing(s);
    }
    match ((0..BODIES).find_map(|_| complete(&body(s), check, g.today)), g.profile) {
        (Some(v), SurrogateProfile::Valid) => Some(v),
        (Some(v), SurrogateProfile::Invalid) => spoil(&v, check, g.today, s),
        (None, SurrogateProfile::Invalid) if s.is_last() => failing(s),
        (None, _) => None,
    }
}

/// The letters the leading class letter of a `kind` value is drawn from, when the check alone would let it change
/// class: an NIE starts with X, Y or Z (a foreigner's number) or K, L or M (NIF classes the NIE check accepts).
fn leading_class(kind: &str, value: &str) -> Option<&'static [u8]> {
    match (kind, value.chars().next()?.to_ascii_uppercase()) {
        ("ES_NIE", 'X' | 'Y' | 'Z') => Some(b"XYZ"),
        ("ES_NIE", 'K' | 'L' | 'M') => Some(b"KLM"),
        _ => None,
    }
}

/// `value` with every ASCII digit and letter drawn again in its class and case; separators kept.
pub(crate) fn redraw(value: &str, s: &mut Stream<'_>) -> String {
    value
        .chars()
        .map(|c| match c {
            '0'..='9' => s.digit(),
            'A'..='Z' => s.upper(),
            'a'..='z' => s.upper().to_ascii_lowercase(),
            _ => c,
        })
        .collect()
}

/// The characters a position of class `c` may take.
fn class(c: char) -> &'static [u8] {
    match c {
        '0'..='9' => b"0123456789",
        'a'..='z' => b"abcdefghijklmnopqrstuvwxyz",
        _ => b"ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    }
}

/// `body` made valid by changing its last letter or digit, else its last two; None when no such change passes.
fn complete(body: &str, check: Check, today: Date) -> Option<String> {
    let mut chars: Vec<char> = body.chars().collect();
    let slots: Vec<usize> = (0..chars.len()).filter(|&i| chars[i].is_ascii_alphanumeric()).collect();
    let &last = slots.last()?;
    for &a in class(chars[last]) {
        chars[last] = char::from(a);
        let c: String = chars.iter().collect();
        if check.passes(&c, today) {
            return Some(c);
        }
    }
    let &prev = slots.get(slots.len().checked_sub(2)?)?;
    for &a in class(chars[prev]) {
        chars[prev] = char::from(a);
        for &b in class(chars[last]) {
            chars[last] = char::from(b);
            let c: String = chars.iter().collect();
            if check.passes(&c, today) {
                return Some(c);
            }
        }
    }
    None
}

/// A valid identifier made invalid by a different last letter or digit: the check characters are wrong.
fn spoil(valid: &str, check: Check, today: Date, s: &mut Stream<'_>) -> Option<String> {
    let mut chars: Vec<char> = valid.chars().collect();
    let last = chars.iter().rposition(char::is_ascii_alphanumeric)?;
    let options = class(chars[last]);
    let start = s.index(options.len());
    (0..options.len()).map(|k| char::from(options[(start + k) % options.len()])).find_map(|c| {
        chars[last] = c;
        let candidate: String = chars.iter().collect();
        (!check.passes(&candidate, today)).then_some(candidate)
    })
}

/// A valid identifier of type `kind` in the layout of `template` (for tests: a synthetic original).
#[cfg(test)]
pub(crate) fn valid_like(kind: &str, template: &str, s: &mut Stream<'_>, today: Date) -> Option<String> {
    let check = check_of(kind)?;
    (0..BODIES * 64).find_map(|_| complete(&redraw(template, s), check, today))
}
