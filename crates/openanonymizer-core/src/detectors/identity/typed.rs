//! Checksum-typed identifiers: one pattern and check per scheme (DNI, NIE, CIF, RUT, CURP, RFC, the digit
//! schemes, cards and IBANs), then international phone numbers and the national registry.

use crate::cues::{Cues, NEG};
use crate::detectors::identity::acronym::tight_gap;
use crate::detectors::identity::quantity::timestamp;
use crate::detectors::identity::registry::registry_ids;
use crate::detectors::identity::{
    strip_separators, LazyRx, LazySet, CUE_WINDOW, MIN_DIGITS_FOR_TYPED, NEG_WINDOW, SEP,
};
use crate::detectors::payment::iban::iban_typed;
use crate::detectors::phone::intl_phones;
use crate::detectors::{Detector, Match, Reason};
use crate::matching::{Rx, RxMatch};
use crate::text::chars::{count_digits, is_digit};
use crate::text::{slice_clamped, Text};
use crate::{rule, rules};
use openanonymizer_stdnum::{custom as validators, Scheme};
use std::sync::LazyLock;

static LONG_NUMBER: LazyRx = rule!("identity.rx_num");
static DNI: LazyRx = rule!("identity.rx_dni");
static NIE: LazyRx = rule!("identity.rx_nie");
static CIF: LazyRx = rule!("identity.rx_cif");
static RUT: LazyRx = rule!("identity.rx_rut");
static IBAN: LazyRx = rule!("identity.rx_iban");
static CURP: LazyRx = rule!("identity.rx_curp");
static RFC: LazyRx = rule!("identity.rx_rfc");
static DNI_PRINTED: LazyRx = rule!("identity.dni_printed");
static NHS_334: LazyRx = rule!("identity.nhs_334");
static WEAK: LazySet = set!("identity.weak");

fn digits_ok(raw: &str) -> Option<String> {
    let rt = Text::new(raw);
    let mut real = 0usize;
    let mut last = 0usize;
    let mut groups: Vec<String> = vec![];
    for m in SEP.find_all(&rt, 0, rt.len()) {
        groups.push(rt.sub(last, m.start).to_string());
        last = m.end;
    }
    groups.push(rt.sub(last, rt.len()).to_string());
    for g in &groups {
        if g.is_empty() {
            continue;
        }
        let n = g.chars().filter(|&c| is_digit(c)).count();
        if n == 0 {
            return None;
        }
        real += n;
    }
    let d = validators::deleet(&strip_separators(raw));
    if real * 10 >= d.chars().count() * 6 {
        Some(d)
    } else {
        None
    }
}

/// The EAN-13 check. Kept apart from stdnum's "ean" on purpose: that one rejects non-ASCII digits, while this one
/// takes whatever the caller's `is_digit` filter let through, a non-ASCII digit counting as 0. Unifying them would
/// change which values pass.
fn ean13(d: &str) -> bool {
    let v: Vec<u32> = d.chars().map(|c| c.to_digit(10).unwrap_or(0)).collect();
    let s: u32 = v[..12].iter().enumerate().map(|(i, &c)| c * if i % 2 == 1 { 3 } else { 1 }).sum();
    (10 - s % 10) % 10 == v[12]
}

fn num(m: &RxMatch, text: &Text) -> Option<Match> {
    let raw = m.as_str(text);
    let d = digits_ok(raw)?;
    let n = d.chars().count();
    let a = m.start;
    // neither scheme reads the date
    if n == 10 && Scheme::GbNhs.is_valid(&d) {
        return Some(Match::new(a, m.end, "UK_NHS", d, Reason::Checksum));
    }
    if n == 11 && Scheme::ArCuit.is_valid(&d) {
        return Some(Match::new(a, m.end, "AR_CUIT", d, Reason::Checksum));
    }
    if n == 12 && validators::nss_es(&d) {
        return Some(Match::new(a, m.end, "ES_NSS", d, Reason::Checksum));
    }
    if n >= 13 {
        if validators::card(&d) {
            return Some(Match::new(a, m.end, "CARD", d, Reason::Checksum));
        }
        let rt = Text::new(raw);
        let cuts: Vec<usize> = SEP.find_all(&rt, 0, rt.len()).iter().map(|g| g.start).collect();
        for &cut in cuts.iter().rev() {
            let d2 = validators::deleet(&strip_separators(rt.sub(0, cut)));
            if d2.chars().count() < 13 {
                break;
            }
            if validators::card(&d2) {
                return Some(Match::new(a, a + cut, "CARD", d2, Reason::Checksum));
            }
        }
    }
    None
}

fn dni(m: &RxMatch, text: &Text) -> Option<Match> {
    let c: Vec<char> = strip_separators(m.as_str(text)).chars().collect();
    if count_digits(slice_clamped(&c, 0, 8)) < 5 || c[0] == 'Z' {
        return None;
    }
    let v =
        validators::deleet(&slice_clamped(&c, 0, 8).iter().collect::<String>()) + &(c[8].to_string()).to_uppercase();
    if Scheme::EsDni.is_valid(&v) {
        Some(Match::new(m.start, m.end, "ES_DNI", v, Reason::Checksum))
    } else {
        None
    }
}

fn nie(m: &RxMatch, text: &Text) -> Option<Match> {
    let c: Vec<char> = strip_separators(m.as_str(text)).chars().collect();
    if count_digits(slice_clamped(&c, 1, 8)) < 5 {
        return None;
    }
    let v = (c[0].to_string()).to_uppercase()
        + &validators::deleet(&slice_clamped(&c, 1, 8).iter().collect::<String>())
        + &(c[8].to_string()).to_uppercase();
    if validators::nie(&v) {
        Some(Match::new(m.start, m.end, "ES_NIE", v, Reason::Checksum))
    } else {
        None
    }
}

fn cif(m: &RxMatch, text: &Text) -> Option<Match> {
    let c: Vec<char> = strip_separators(m.as_str(text)).chars().collect();
    if count_digits(slice_clamped(&c, 1, 8)) < 5 {
        return None;
    }
    let v =
        c[0].to_string() + &validators::deleet(&slice_clamped(&c, 1, 8).iter().collect::<String>()) + &c[8].to_string();
    if Scheme::EsCif.is_valid(&v) {
        Some(Match::new(m.start, m.end, "ES_CIF", v, Reason::Checksum))
    } else {
        None
    }
}

fn rut(m: &RxMatch, text: &Text) -> Option<Match> {
    let v = (m.as_str(text).replace(['.', '-'], "")).to_uppercase();
    if Scheme::ClRut.is_valid(&v) {
        Some(Match::new(m.start, m.end, "CL_RUT", v, Reason::Checksum))
    } else {
        None
    }
}

fn curp(m: &RxMatch, text: &Text) -> Option<Match> {
    let c: Vec<char> = strip_separators(m.as_str(text)).chars().collect();
    let st = |a: usize, b: usize| slice_clamped(&c, a, b).iter().collect::<String>();
    let v: Vec<char> =
        (st(0, 4) + &validators::deleet(&st(4, 10)) + &st(10, 17) + &validators::deleet(&st(17, 18))).chars().collect();
    let alt: String = slice_clamped(&v, 0, 16).iter().collect::<String>()
        + &validators::deleet(&st(16, 17))
        + &slice_clamped(&v, 17, 18).iter().collect::<String>();
    for cand in [v.iter().collect::<String>(), alt] {
        if Scheme::MxCurp.is_valid(&cand) {
            return Some(Match::new(m.start, m.end, "MX_CURP", cand, Reason::Checksum));
        }
    }
    None
}

fn rfc(m: &RxMatch, text: &Text) -> Option<Match> {
    let c: Vec<char> = strip_separators(m.as_str(text)).chars().collect();
    let n = c.len();
    let st = |a: usize, b: usize| slice_clamped(&c, a, b).iter().collect::<String>();
    let v = st(0, n.saturating_sub(9))
        + &validators::deleet(&st(n.saturating_sub(9), n.saturating_sub(3)))
        + &st(n.saturating_sub(3), n);
    let vc: Vec<char> = v.chars().collect();
    let alt = slice_clamped(&vc, 0, vc.len() - 1).iter().collect::<String>()
        + &validators::deleet(&vc[vc.len() - 1].to_string());
    for cand in [v, alt] {
        if validators::rfc(&cand) {
            return Some(Match::new(m.start, m.end, "MX_RFC", cand, Reason::Checksum));
        }
    }
    None
}

fn scan(rx: &Rx, text: &Text, f: fn(&RxMatch, &Text) -> Option<Match>) -> Vec<Match> {
    let mut out = vec![];
    let mut pos = 0;
    while let Some(m) = rx.find(text, pos, text.len()) {
        match f(&m, text) {
            Some(r) => {
                pos = r.end;
                out.push(r);
            }
            None => pos = m.start + 1,
        }
        if pos > text.len() {
            break;
        }
    }
    out
}

/// A typed detector: its compiled pattern's match -> a finding (after the checksum / context checks).
type Finder = fn(&RxMatch, &Text) -> Option<Match>;

pub fn typed(text: &Text, cues: &Cues) -> Vec<Match> {
    let mut out = vec![];
    let table: [(&Rx, Finder); 8] = [
        (&LONG_NUMBER, num),
        (&DNI, dni),
        (&NIE, nie),
        (&CIF, cif),
        (&RUT, rut),
        (&CURP, curp),
        (&RFC, rfc),
        (&IBAN, iban_typed),
    ];
    for (rx, f) in table {
        for mt in scan(rx, text, f) {
            if timestamp(text, mt.start, mt.end) {
                continue;
            }
            if WEAK.contains(&mt.kind) || mt.kind == "CARD" && mt.value.chars().count() == 13 && ean13(&mt.value) {
                if let Some(cue) = cues.before(mt.start, NEG_WINDOW) {
                    if cue.is(NEG)
                        && !(DNI_PRINTED.find(text, mt.start, mt.end).is_some()
                            && !tight_gap(&cues.folded, cue.end, mt.start))
                    {
                        continue;
                    }
                }
            }
            if mt.kind == "UK_NHS" && !NHS_334.is_full_match(text.sub(mt.start, mt.end)) {
                match cues.before(mt.start, CUE_WINDOW) {
                    Some(c) if c.is("UK_NHS") => {}
                    _ => continue,
                }
            }
            out.push(mt);
        }
    }
    out.extend(crate::observe::stage!("intl_phones", intl_phones(text)));
    out.extend(crate::observe::stage!("registry", registry_ids(text, cues)));
    out
}

/// The checksum-typed identifiers and the national registry ([`typed`]), on texts with at least
/// [`MIN_DIGITS_FOR_TYPED`] digits.
#[derive(Debug)]
pub struct Typed;

impl Detector for Typed {
    fn name(&self) -> &'static str {
        "typed"
    }

    fn find(&self, text: &Text, cues: &Cues, _taken: &[Match]) -> Vec<Match> {
        if text.chars().iter().filter(|&&c| is_digit(c)).count() >= MIN_DIGITS_FOR_TYPED {
            typed(text, cues)
        } else {
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::identity::tests::run;

    #[test]
    fn typed_ids_are_checksum_verified() {
        let got = run(typed, "DNI 48213067F NIE Y3150792J BSN 318764520 PESEL 87021403683");
        let kinds: Vec<(&str, &str)> = got.iter().map(|m| (m.2.as_str(), m.3.as_str())).collect();
        assert_eq!(
            kinds,
            [("ES_DNI", "48213067F"), ("ES_NIE", "Y3150792J"), ("NL_BSN", "318764520"), ("PL_PESEL", "87021403683")]
        );
        assert!(got.iter().all(|m| m.4 == Reason::Checksum));
        assert_eq!((got[0].0, got[0].1), (4, 13));
    }

    #[test]
    fn a_single_changed_character_fails_the_check() {
        for s in ["Mi DNI es 48213067G", "BSN 318764521", "PESEL 87021403684"] {
            assert!(run(typed, s).is_empty(), "{s}");
        }
    }

    #[test]
    fn cards_are_typed_by_luhn_and_normalised() {
        let got = run(typed, "card 4917 7320 5146 1285 and 5273 6401 9283 7468");
        let v: Vec<(usize, usize, &str, &str)> = got.iter().map(|m| (m.0, m.1, m.2.as_str(), m.3.as_str())).collect();
        assert_eq!(v, [(5, 24, "CARD", "4917732051461285"), (29, 48, "CARD", "5273640192837468")]);
    }
}
