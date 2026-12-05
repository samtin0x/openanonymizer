//! Company identifiers: VAT, company register and business tax numbers. Company IDs are masked.
//!
//! - A company-ID label (VAT number, USt-IdNr., partita IVA, CVR, org.nr, Y-tunnus, IČO, NIP, ЄДРПОУ, 法人番号 ...)
//!   with a value right after it, or right before it ("67914005 (ЄДРПОУ)"). The value is checked against each
//!   company scheme in turn (`rules/company.toml`, `schemes`): the first that validates gives the type. A value of
//!   the right shape that no scheme accepts is still masked, as `COMPANY_ID_UNVERIFIED`.
//! - Without a label, only a country-prefixed EU VAT number that passes the EU VAT check (ATU12345678,
//!   NL123456789B01): the prefix and the check make it self-identifying.
//!
//! Label words are official names and their usual abbreviations in each supported language.

use crate::cues::{Cues, NEG};
use crate::detectors::identity::registry::compact;
use crate::detectors::{Detector, Match, Reason};
use crate::matching::Rx;
use crate::text::Text;
use crate::{rule, rules};
use openanonymizer_stdnum::Date;
use openanonymizer_stdnum::Scheme;
use std::collections::HashSet;
use std::sync::LazyLock;

/// The type of a labelled value of the right shape that no company scheme accepts.
pub const UNVERIFIED: &str = "COMPANY_ID_UNVERIFIED";

static QUICK: LazyLock<Rx> = rule!("company.quick");
static LABEL_FOLDED: LazyLock<Rx> = LazyLock::new(|| rules::alternation("company.label_f"));
static LABEL_CAPS: LazyLock<Rx> = rule!("company.label_cs");
static GAP: LazyLock<Rx> = rule!("company.gap");
static VALUE: LazyLock<Rx> = rule!("company.value");
static LABEL_AFTER: LazyLock<Rx> = rule!("company.label_after");
static EU_VAT: LazyLock<Rx> = rule!("company.eu_vat");
static YMD: LazyLock<Rx> = rule!("company.ymd");

/// The company schemes, in the order they are tried, with the type each one gives.
static SCHEMES: LazyLock<Vec<(String, Scheme)>> = LazyLock::new(|| {
    rules::words::<Vec<(String, String)>>("company.schemes")
        .into_iter()
        .map(|(kind, name)| {
            let scheme = name.parse().unwrap_or_else(|_| panic!("company.schemes: unknown scheme {name}"));
            (kind, scheme)
        })
        .collect()
});

static TYPES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| SCHEMES.iter().map(|(kind, _)| kind.as_str()).chain([UNVERIFIED]).collect());

/// The furthest a label's value may start after the label's end.
const LABEL_REACH: usize = 30;
/// The longest [`VALUE`]: a three-letter prefix and a separator, then twenty letters or digits with a separator before
/// each but the first.
const VALUE_MAX: usize = 43;
/// The furthest a label may start after the end of the value it follows.
const LABEL_AFTER_REACH: usize = 12;
/// How far back a reference noun (order, invoice...) vetoes a labelled value.
const NEG_REACH: usize = 40;
/// How far back a reference noun vetoes an unlabelled EU VAT number.
const EU_NEG_REACH: usize = 30;

/// Is `kind` one of the types this detector reports?
pub fn is_company_type(kind: &str) -> bool {
    TYPES.contains(kind)
}

/// The type of the first company scheme that accepts `v`.
fn validate(v: &str, today: Date) -> Option<&'static str> {
    let c = compact(v);
    SCHEMES.iter().find(|(_, scheme)| scheme.is_valid_on(&c, today)).map(|(kind, _)| kind.as_str())
}

/// The right shape for an unverified company ID: 7-18 letters and digits, at least 6 of them digits, and not an
/// 8-digit yyyymmdd date.
fn shape_ok(v: &str) -> bool {
    let c = compact(v);
    let n = c.len();
    let digits = c.bytes().filter(u8::is_ascii_digit).count();
    let ct = Text::new(&c);
    (7..=18).contains(&n) && digits >= 6 && YMD.find_exact(&ct, 0, ct.len()).is_none()
}

/// The company-ID labels: the label words on the folded text and the capitalised acronyms on the text, sorted.
fn labels(text: &Text, folded: &Text) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> =
        LABEL_FOLDED.find_all(folded, 0, folded.len()).iter().map(|m| (m.start, m.end)).collect();
    out.extend(LABEL_CAPS.find_all(text, 0, text.len()).iter().map(|m| (m.start, m.end)));
    out.sort_unstable();
    out
}

/// The matches found so far: no span twice, none inside a span an earlier detector took.
struct Found<'a> {
    text: &'a Text,
    taken: &'a [Match],
    seen: HashSet<(usize, usize)>,
    out: Vec<Match>,
}

impl<'a> Found<'a> {
    fn new(text: &'a Text, taken: &'a [Match]) -> Self {
        Found { text, taken, seen: HashSet::new(), out: vec![] }
    }

    /// Is `a..b` reported already, or inside a span an earlier detector took?
    fn refused(&self, a: usize, b: usize) -> bool {
        self.seen.contains(&(a, b)) || self.taken.iter().any(|t| t.start <= a && t.end >= b)
    }

    fn add(&mut self, a: usize, b: usize, kind: &str, reason: Reason) {
        if self.refused(a, b) {
            return;
        }
        self.seen.insert((a, b));
        self.out.push(Match::new(a, b, kind, self.text.sub(a, b), reason));
    }

    /// A labelled value: its scheme's type when one validates it, else unverified when it has the shape.
    fn add_labelled(&mut self, a: usize, b: usize, today: Date) {
        if self.refused(a, b) {
            return; // no need to run the schemes
        }
        let v = self.text.sub(a, b);
        if let Some(kind) = validate(v, today) {
            self.add(a, b, kind, Reason::Checksum);
        } else if shape_ok(v) {
            self.add(a, b, UNVERIFIED, Reason::Context);
        }
    }
}

/// Values right after a label ("USt-IdNr.: DE 974 717 429"), unless a reference noun stands between the two.
fn values_after_labels(found: &mut Found<'_>, cues: &Cues, labels: &[(usize, usize)]) {
    let text = found.text;
    for &(_, lb) in labels {
        let start = GAP.find_anchored(text, lb, text.len()).map_or(lb, |g| g.end);
        let Some(m) = VALUE.find_anchored(text, start, text.len()) else { continue };
        if m.start - lb > LABEL_REACH {
            continue;
        }
        if cues.before(m.start, NEG_REACH).is_some_and(|c| c.is(NEG) && c.end > lb) {
            continue; // "BTW order nr 41838159": the number is the order's
        }
        found.add_labelled(m.start, m.end, cues.today);
    }
}

/// Could a value that a scheme or the unverified shape accepts end at `b`, with only the filler of [`LABEL_AFTER`]
/// up to the label at `la`? A [`VALUE`] ends with an ASCII letter or digit that is not followed by another, and lies
/// in the run before `b` of letters and digits with single separators between them (at most [`VALUE_MAX`]
/// characters). That run must hold six letters or digits, three of them digits: the fewest any scheme accepts
/// (`GBGD123`, a UK government department).
fn value_end_before(text: &Text, f: &Text, b: usize, la: usize) -> bool {
    if b == 0 || !text.ch(b - 1).is_ascii_alphanumeric() || (b < text.len() && text.ch(b).is_ascii_alphanumeric()) {
        return false;
    }
    let (mut alnum, mut digits) = (0, 0);
    let mut i = b;
    while i > 0 && b - i < VALUE_MAX {
        let c = text.ch(i - 1);
        if c.is_ascii_alphanumeric() {
            alnum += 1;
            digits += usize::from(c.is_ascii_digit());
        } else if !(" .-/".contains(c) && i >= 2 && text.ch(i - 2).is_ascii_alphanumeric()) {
            break;
        }
        i -= 1;
    }
    alnum >= 6 && digits >= 3 && LABEL_AFTER.find_exact(f, b, la).is_some()
}

/// Values right before a label ("67914005 (ЄДРПОУ)", "Number 979621337, our org.nr.").
fn values_before_labels(found: &mut Found<'_>, cues: &Cues, labels: &[(usize, usize)]) {
    let (text, f) = (found.text, &cues.folded);
    // the value scan below runs over the whole text, so first rule it out where no label has room for a value
    let room = |&(la, _): &(usize, usize)| {
        (la.saturating_sub(LABEL_AFTER_REACH)..=la).any(|b| value_end_before(text, f, b, la))
    };
    if !labels.iter().any(room) {
        return;
    }
    for m in VALUE.find_all(text, 0, text.len()) {
        let b = m.end;
        let Some(&(la, _)) = labels.iter().find(|&&(la, _)| la >= b && la - b <= LABEL_AFTER_REACH) else { continue };
        if LABEL_AFTER.find_exact(f, b, la).is_none() {
            continue;
        }
        found.add_labelled(m.start, b, cues.today);
    }
}

/// Country-prefixed EU VAT numbers that pass the check, with no label needed.
fn prefixed_eu_vat(found: &mut Found<'_>, cues: &Cues) {
    let text = found.text;
    for m in EU_VAT.find_all(text, 0, text.len()) {
        if cues.before(m.start, EU_NEG_REACH).is_some_and(|c| c.is(NEG)) {
            continue; // "HR-REF: ...", "order SE..."
        }
        let c = compact(m.as_str(text));
        if c.len() >= 9 && Scheme::EuVat.is_valid_on(&c, cues.today) {
            found.add(m.start, m.end, "EU_VAT", Reason::Checksum);
        }
    }
}

/// The company identifiers in `text`: labelled values (checked, or unverified) and prefixed EU VAT numbers.
pub fn companies(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    if QUICK.find(text, 0, text.len()).is_none() {
        return vec![];
    }
    let labels = labels(text, &cues.folded);
    let mut found = Found::new(text, taken);
    values_after_labels(&mut found, cues, &labels);
    if !labels.is_empty() {
        values_before_labels(&mut found, cues, &labels);
    }
    prefixed_eu_vat(&mut found, cues);
    found.out
}

/// Company VAT, register and tax numbers ([`companies`]).
#[derive(Debug)]
pub struct Companies;

impl Detector for Companies {
    fn name(&self) -> &'static str {
        "companies"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        companies(text, cues, taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: Date = (2026, 1, 15);

    // Every value below is synthetic: random digits with their check digits computed.

    fn find_with(s: &str, taken: &[Match]) -> Vec<(usize, usize, String, Reason)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, TODAY, false);
        companies(&t, &cues, taken).into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect()
    }

    fn find(s: &str) -> Vec<(usize, usize, String, Reason)> {
        find_with(s, &[])
    }

    fn checked(a: usize, b: usize, kind: &str) -> (usize, usize, String, Reason) {
        (a, b, kind.to_owned(), Reason::Checksum)
    }

    fn unverified(a: usize, b: usize) -> (usize, usize, String, Reason) {
        (a, b, UNVERIFIED.to_owned(), Reason::Context)
    }

    #[test]
    fn the_first_scheme_that_validates_names_the_value() {
        let v = |s: &str| validate(s, TODAY);
        assert_eq!(v("DE 974717429"), Some("EU_VAT"), "a country prefix makes it an EU VAT number");
        assert_eq!(v("974717429"), Some("EE_KMKR"), "ee.kmkr is tried before de.vat");
        assert_eq!(v("46651220"), Some("HU_ADOSZAM"), "hu.anum is tried before fi.ytunnus");
        assert_eq!(v("41838159"), Some("DK_CVR"));
        assert_eq!(v("12-3456789"), Some("US_EIN"));
        assert_eq!(v("67914005"), Some("UA_EDRPOU"));
        assert_eq!(v("979621337MVA"), Some("NO_MVA"));
        assert_eq!(v("02137160848"), Some("IT_PIVA"));
        assert_eq!(v("8916143361436"), Some("JP_CORPORATE"));
        assert_eq!(v("144287735A4PMBPK1H"), Some("CN_USCC"));
        assert_eq!(v("41838158"), None);
    }

    #[test]
    fn the_unverified_shape_needs_length_and_digits_and_is_not_a_date() {
        assert!(shape_ok("1234567"));
        assert!(shape_ok("58392017465839201X"));
        assert!(shape_ok("20241315"), "month 13: not a date");
        assert!(!shape_ok("20240315"), "a yyyymmdd date");
        assert!(!shape_ok("123456"), "too short");
        assert!(!shape_ok("5839201746583920174"), "too long");
        assert!(!shape_ok("AB12345C"), "fewer than six digits");
    }

    #[test]
    fn labels_are_found_on_the_folded_text_and_acronyms_in_capitals() {
        let s = "Firma: KVK 41838159; IČO 27062235; ein Tag; Vergi No 5839201746";
        let t = Text::new(s);
        let cues = Cues::new(&t, TODAY, false);
        let got: Vec<&str> = labels(&t, &cues.folded).into_iter().map(|(a, b)| t.sub(a, b)).collect();
        assert_eq!(got, ["KVK 41838159", "IČO", "IČO", "Vergi No"], "IČO is both a label word and an acronym");
    }

    #[test]
    fn a_value_after_a_label_is_checked() {
        assert_eq!(
            find("Our VAT number: DE974717429, invoices go to the Hamburg office."),
            [checked(16, 27, "EU_VAT")]
        );
        assert_eq!(find("CVR: 41838159, CVR: 76188971."), [checked(5, 13, "DK_CVR"), checked(20, 28, "DK_CVR")]);
        assert_eq!(find("btw-nummer: NL063064674B02"), [checked(12, 26, "EU_VAT")]);
        assert_eq!(find("EIN: 12-3456789."), [checked(5, 15, "US_EIN")]);
        assert_eq!(find("Y-tunnus: 4665122-0."), [checked(10, 19, "HU_ADOSZAM")]);
    }

    #[test]
    fn a_labelled_value_that_no_scheme_accepts_is_unverified() {
        assert_eq!(find("Registered company number 08374615, Cardiff"), [unverified(26, 34)]);
        assert_eq!(find("BTW: 41838158 x"), [unverified(5, 15)], "the value runs on over a single space");
        assert_eq!(find("Org.nr: 12345."), [], "too short for an unverified ID");
    }

    #[test]
    fn a_value_before_a_label_is_checked() {
        assert_eq!(find("67914005 (ЄДРПОУ) зареєстровано"), [checked(0, 8, "UA_EDRPOU")]);
        assert_eq!(find("Number 979621337 (Org.nr) here"), [unverified(0, 16)]);
        assert_eq!(find("Number 979621337, our org.nr."), [unverified(0, 16)], "a possessive may stand between");
    }

    #[test]
    fn a_value_before_a_label_needs_room_for_three_digits() {
        assert_eq!(
            find("Dept, GBGD123 (VAT), filed 2024"),
            [checked(6, 13, "GB_VAT")],
            "the fewest digits of any scheme"
        );
        assert_eq!(find("Dept, GBGD12 (VAT), filed 2024"), []);
        let t = Text::new("Dept, GBGD123 (VAT) and our VAT 2024");
        let f = Text::new(&crate::text::fold::fold(t.as_str()));
        assert!(value_end_before(&t, &f, 13, 15));
        assert!(!value_end_before(&t, &f, 12, 15), "a value is not followed by a letter or digit");
        assert!(!value_end_before(&t, &f, 27, 28), "\"and our\" holds no digits");
    }

    #[test]
    fn a_prefixed_eu_vat_number_needs_no_label() {
        assert_eq!(find("Bill to ATU98578583 by Friday please"), [checked(8, 19, "EU_VAT")]);
        assert_eq!(find("contact DE 974717429 now"), [checked(8, 20, "EU_VAT")]);
        assert_eq!(find("DE974717429-A is a part code"), [], "a hyphen after it makes it a code");
        assert_eq!(find("contact DE 974717428 now"), [], "the check fails");
    }

    #[test]
    fn a_reference_noun_vetoes_the_value() {
        assert_eq!(find("BTW order nr 41838159 x"), [], "the order's number, between label and value");
        assert_eq!(find("BTW nr 41838159 x"), [unverified(7, 17)]);
        assert_eq!(find("Pay invoice 4471 to NL857983039B02 asap"), []);
        assert_eq!(find("order SE556677889901 has shipped"), []);
        assert_eq!(find("Ref DE974717429 attached"), []);
    }

    #[test]
    fn no_label_no_value() {
        assert_eq!(find("Tel. 41838159 x"), []);
        assert_eq!(find("ein: 12-3456789."), [], "a lower-case acronym is an ordinary word");
        assert_eq!(find("VAT number: 123 456 789"), [], "no run of four digits");
    }

    #[test]
    fn a_span_is_reported_once_and_not_inside_a_taken_one() {
        let taken = [Match::new(0, 20, "PHONE", "", Reason::Context)];
        assert_eq!(find_with("CVR: 41838159, CVR: 76188971.", &taken), [checked(20, 28, "DK_CVR")]);
        let taken = [Match::new(6, 13, "PHONE", "", Reason::Context)];
        assert_eq!(find_with("CVR: 41838159.", &taken), [checked(5, 13, "DK_CVR")], "a partial overlap is not inside");
        assert_eq!(find("IČO: 27062235."), [checked(5, 13, "GR_AFM")], "two labels, one value");
    }

    #[test]
    fn every_type_is_a_company_type() {
        for (kind, _) in SCHEMES.iter() {
            assert!(is_company_type(kind), "{kind}");
        }
        assert!(is_company_type(UNVERIFIED));
        assert!(!is_company_type("IBAN"));
        assert_eq!(SCHEMES.len(), 49);
    }
}
