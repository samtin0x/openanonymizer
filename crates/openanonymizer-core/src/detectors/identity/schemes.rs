//! Label-first typing (`rules/schemes.toml`): a label that names an identifier scheme types the value bound to it.
//!
//! Several national schemes accept the same digits (a Luhn number is a Canadian SIN and an Israeli ID; a 9-digit
//! 11-proof is a Dutch BSN and an Australian TFN), and labels such as "NIF", "RUT", "DNI" or "cédula" are shared by
//! several countries. The finders type a value by the first check it passes or by their cue's kind; this pass runs
//! on the resolved findings and lets a label that names a scheme decide: the label's first scheme whose check the
//! value passes, else its first scheme whose shape the value has, else the label's generic type. Spans never
//! change, only types (and the reason, which says whether the named scheme's check passed).

use crate::cues::{Cue, Cues};
use crate::detectors::company;
use crate::detectors::identity::acronym::acronym_key;
use crate::detectors::identity::binding::bound_cue;
use crate::detectors::identity::registry::{self, Tier};
use crate::detectors::identity::runs::runs;
use crate::detectors::identity::{CUE_WINDOW, UNVERIFIED};
use crate::detectors::{Match, Reason};
use crate::matching::{RuleSpec, Rx};
use crate::rules;
use crate::text::chars::{self, is_alphabetic};
use crate::text::Text;
use openanonymizer_stdnum::custom::{self, acronym_check_on, acronym_spec};
use openanonymizer_stdnum::{Date, Scheme};
use std::collections::HashSet;
use std::sync::LazyLock;

/// How a label must be written in the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Case {
    /// Any way.
    #[default]
    Any,
    /// Every letter a capital ("TFN").
    Upper,
    /// Every word starting with a capital ("My Number", "MY NUMBER").
    Capital,
}

/// One `[[label]]` entry of the rule file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelEntry {
    rule: RuleSpec,
    #[serde(default)]
    case: Case,
    #[serde(default)]
    over: Vec<String>,
    schemes: Vec<String>,
    generic: String,
}

struct Label {
    rx: Rx,
    case: Case,
    over: Vec<String>,
    schemes: Vec<String>,
    generic: String,
}

/// One `[[scheme]]` entry of the rule file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemeEntry {
    #[serde(rename = "type")]
    typ: String,
    check: Option<String>,
    shape: String,
}

/// A check of a scheme: a python-stdnum scheme or a validator of the `custom` module.
#[derive(Clone, Copy, Debug)]
enum Check {
    Stdnum(Scheme),
    Custom(fn(&str) -> bool),
}

impl Check {
    fn parse(name: &str) -> Check {
        match name.strip_prefix("custom.") {
            Some("au_tfn") => Check::Custom(custom::au_tfn),
            Some("jp_my_number") => Check::Custom(custom::jp_my_number),
            Some("nie") => Check::Custom(custom::nie),
            Some(other) => panic!("schemes.toml: no custom check {other}"),
            None => Check::Stdnum(name.parse().unwrap_or_else(|_| panic!("schemes.toml: no scheme {name}"))),
        }
    }

    fn passes(self, v: &str, today: Date) -> bool {
        match self {
            Check::Stdnum(s) => s.is_valid_on(v, today),
            Check::Custom(f) => f(v),
        }
    }
}

struct SchemeDef {
    typ: String,
    check: Option<Check>,
    shape: Rx,
}

struct Table {
    labels: Vec<Label>,
    schemes: Vec<SchemeDef>,
    /// The types a label may replace.
    retype: HashSet<String>,
    /// The registry types of the strong tier: their check (letters, a date and a check, or two check digits)
    /// identifies a value on its own.
    strong: HashSet<String>,
}

impl Table {
    fn scheme(&self, typ: &str) -> &SchemeDef {
        self.schemes.iter().find(|s| s.typ == typ).unwrap_or_else(|| panic!("schemes.toml: no [[scheme]] {typ}"))
    }
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let table = &rules::file("schemes").table;
    let labels: Vec<LabelEntry> =
        table["label"].clone().try_into().unwrap_or_else(|e| panic!("schemes.toml [[label]]: {e}"));
    let schemes: Vec<SchemeEntry> =
        table["scheme"].clone().try_into().unwrap_or_else(|e| panic!("schemes.toml [[scheme]]: {e}"));
    let schemes: Vec<SchemeDef> = schemes
        .into_iter()
        .map(|s| SchemeDef {
            check: s.check.as_deref().map(Check::parse),
            shape: Rx::from_spec(&RuleSpec { regex: Some(s.shape), ..RuleSpec::default() }),
            typ: s.typ,
        })
        .collect();
    let labels: Vec<Label> = labels
        .into_iter()
        .map(|l| Label {
            rx: crate::observe::in_family("scheme labels", || Rx::from_spec(&l.rule)),
            case: l.case,
            over: l.over,
            schemes: l.schemes,
            generic: l.generic,
        })
        .collect();
    let mut retype = rules::set("schemes.retype");
    retype.extend(registry::TYPES.iter().cloned());
    for l in &labels {
        retype.extend(l.schemes.iter().cloned());
        retype.insert(l.generic.clone());
    }
    let strong = registry::SPECS
        .iter()
        .filter(|s| s.tier == Tier::Strong)
        .map(|s| s.typ.clone())
        .chain((8..=15).flat_map(registry::bare).filter(|s| s.tier == Tier::Strong).map(|s| s.typ.to_string()))
        .collect();
    Table { labels, schemes, retype, strong }
});

/// Whether the label `raw` (as written in the text) is written as `case` asks.
fn case_ok(raw: &[char], case: Case) -> bool {
    match case {
        Case::Any => true,
        Case::Upper => raw.iter().filter(|&&c| is_alphabetic(c)).all(|&c| chars::is_upper(c)),
        Case::Capital => raw
            .iter()
            .enumerate()
            .filter(|&(i, &c)| is_alphabetic(c) && (i == 0 || !is_alphabetic(raw[i - 1])))
            .all(|(_, &c)| chars::is_upper(c)),
    }
}

/// The forms of a value a scheme's check and shape are tried on, in order: the letters and digits of the text
/// (`raw`) in capitals, its digits alone (a value that runs on into a word), and the letters and digits of the
/// finding's normalised value (look-alike letters read as digits, a spoken or regrouped number).
fn forms(raw: &str, value: &str) -> Vec<String> {
    let alnum =
        |s: &str| -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_uppercase).collect() };
    let digits: String = raw.chars().filter(|&c| chars::is_digit(c)).collect();
    let mut out: Vec<String> = vec![];
    for f in [alnum(raw), digits, alnum(value)] {
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// What a label may do to a finding.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Any of the three steps: an identifier typed by a cue, by an ambiguous check or left unverified.
    Full,
    /// Only a passing check of a named scheme: a value of another kind (a phone number, a card, a company number)
    /// or a value its own strong check identifies (a check with letters or two check digits), which a label
    /// naming another scheme does not overrule.
    CheckedOnly,
}

/// The type and reason the label gives a value of `forms` (see [`forms`]).
fn label_type(table: &Table, label: &Label, forms: &[String], today: Date, scope: Scope) -> Option<(String, Reason)> {
    let named = || label.schemes.iter().map(|t| table.scheme(t));
    if let Some(s) = named().find(|s| s.check.is_some_and(|c| forms.iter().any(|v| c.passes(v, today)))) {
        return Some((s.typ.clone(), Reason::Checksum));
    }
    if scope == Scope::CheckedOnly {
        return None;
    }
    let shaped = |s: &SchemeDef| {
        forms.iter().any(|v| {
            let vt = Text::new(v);
            s.shape.find_exact(&vt, 0, vt.len()).is_some()
        })
    };
    match named().find(|s| shaped(s)) {
        Some(s) => Some((s.typ.clone(), Reason::Context)),
        None => Some((label.generic.clone(), Reason::Context)),
    }
}

/// The type and reason an acronym of the acronym table with a check (`key`, "PESEL", "OIB", "ΑΜΚΑ") gives a value
/// of `forms`: its type when one form's digits pass its check, else `ID_UNVERIFIED`, the acronym path's own
/// convention (an acronym such as "CUI" names schemes of several countries).
fn acronym_type(key: &str, forms: &[String], today: Date, scope: Scope) -> Option<(String, Reason)> {
    let spec = acronym_spec(key)?;
    let typ = spec.typ?;
    let digits = |v: &String| v.chars().filter(|&c| chars::is_digit(c)).collect::<String>();
    if forms.iter().any(|v| acronym_check_on(key, &digits(v), today) == Some(true)) {
        return Some((typ.to_string(), Reason::Checksum));
    }
    (scope == Scope::Full).then(|| (UNVERIFIED.to_string(), Reason::Context))
}

/// What names the scheme of a finding: an entry of the scheme labels, or an acronym with a check.
enum Namer<'t> {
    Label(&'t Label),
    Acronym(String),
}

/// The scheme label or acronym the cue at `cue` is, for a finding of type `kind`.
fn namer<'t>(table: &'t Table, text: &Text, cues: &Cues, cue: &Cue, kind: &str) -> Option<Namer<'t>> {
    let f = &cues.folded;
    let cue_text = Text::new(f.sub(cue.start, cue.end));
    let raw = text.slice(cue.start, cue.end);
    let identifier = table.retype.contains(kind) || company::is_company_type(kind);
    let label = table.labels.iter().find(|l| {
        (identifier || l.over.iter().any(|o| o == kind))
            && l.rx.find_exact(&cue_text, 0, cue_text.len()).is_some()
            && case_ok(raw, l.case)
    });
    if let Some(l) = label {
        return Some(Namer::Label(l));
    }
    let key = acronym_key(text, f, cue).filter(|k| identifier && acronym_spec(k).is_some_and(|s| s.check.is_some()))?;
    Some(Namer::Acronym(key))
}

/// Retypes the findings of `found` (resolved, in `text`) that a label naming an identifier scheme binds.
pub(crate) fn label_types(text: &Text, cues: &Cues, found: &mut [Match]) {
    if cues.items.is_empty() {
        return;
    }
    let table = &*TABLE;
    let mut blockers: Option<Vec<(usize, usize)>> = None;
    for m in found.iter_mut() {
        let Some(cue) = cues.before(m.start, CUE_WINDOW) else { continue };
        let Some(named) = namer(table, text, cues, cue, &m.kind) else { continue };
        let blk = blockers.get_or_insert_with(|| {
            let mut v = runs(text, cues);
            v.sort_unstable();
            v
        });
        if bound_cue(text, cues, m.start, blk, Some(m.end)).is_none_or(|c| c.start != cue.start) {
            continue;
        }
        // an identifier typed by a cue, by an ambiguous check or left unverified; a phone number, a card or a
        // company number, and a value its own strong check identifies, take a named scheme only when they pass its
        // check
        let full = table.retype.contains(&m.kind) && !(m.reason == Reason::Checksum && table.strong.contains(&m.kind));
        let scope = if full { Scope::Full } else { Scope::CheckedOnly };
        let forms = forms(text.sub(m.start, m.end), &m.value);
        let typed = match named {
            Namer::Label(label) => label_type(table, label, &forms, cues.today, scope),
            Namer::Acronym(key) => acronym_type(&key, &forms, cues.today, scope),
        };
        // a label that confirms the type leaves the finding as it is
        if let Some((kind, reason)) = typed.filter(|(kind, _)| *kind != m.kind) {
            m.kind = kind;
            m.reason = reason;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Date as Day, Redactor};

    /// (type, value, reason) of every finding in `s`, on a fixed day.
    fn found(s: &str) -> Vec<(String, String, Reason)> {
        let r = Redactor::builder().today(Day::new(2026, 11, 30).unwrap()).build();
        r.analyze(s).unwrap().matches.into_iter().map(|m| (m.kind, m.value, m.reason)).collect()
    }

    fn typed(s: &str) -> (String, Reason) {
        let got = found(s);
        assert_eq!(got.len(), 1, "{s:?}: {got:?}");
        (got[0].0.clone(), got[0].2)
    }

    #[test]
    fn every_label_names_known_schemes_and_compiles() {
        let table = &*TABLE;
        for l in &table.labels {
            for t in &l.schemes {
                let _ = table.scheme(t);
            }
        }
        assert!(table.retype.contains("CA_SIN") && table.retype.contains("NL_BSN") && !table.retype.contains("PHONE"));
        assert!(table.strong.contains("BR_CPF") && !table.strong.contains("NL_BSN"));
    }

    #[test]
    fn a_label_is_written_as_its_case_asks() {
        let c = |s: &str| s.chars().collect::<Vec<char>>();
        assert!(case_ok(&c("My Number"), Case::Capital));
        assert!(case_ok(&c("MY NUMBER"), Case::Capital));
        assert!(!case_ok(&c("my number"), Case::Capital));
        assert!(!case_ok(&c("My number"), Case::Capital));
        assert!(case_ok(&c("TFN"), Case::Upper));
        assert!(!case_ok(&c("Tfn"), Case::Upper));
    }

    #[test]
    fn a_value_is_checked_in_its_written_form_its_digits_and_its_normalised_form() {
        assert_eq!(forms("X7402918B", "X74029188"), ["X7402918B", "7402918", "X74029188"]);
        assert_eq!(forms("47261854\nKraj", "47261854KRA1"), ["47261854KRAJ", "47261854", "47261854KRA1"]);
        assert_eq!(forms("361 098 650", "361098650"), ["361098650"]);
    }

    /// One synthetic value that passes the check of several schemes takes the scheme its label names: the
    /// 9-digit Luhn / 11-proof / mod-11 family, the 12-digit Verhoeff and My Number pair, the 11-digit AMKA, CPF
    /// and TC kimlik numbers, and the 13-digit EMŠO / JMBG.
    #[test]
    fn the_label_picks_the_scheme_of_an_ambiguous_value() {
        // 361098650 passes ca.sin, the AU TFN check, nl.bsn, il.idnr, pt.nif and the HU TAJ check
        for (label, want) in [
            ("SIN", "CA_SIN"),
            ("Social Insurance Number", "CA_SIN"),
            ("NAS", "CA_SIN"),
            ("numéro d'assurance sociale", "CA_SIN"),
            ("TFN", "AU_TFN"),
            ("Tax File Number", "AU_TFN"),
            ("BSN", "NL_BSN"),
            ("burgerservicenummer", "NL_BSN"),
            ("teudat zehut", "IL_ID"),
            ("מספר תעודת זהות", "IL_ID"),
            ("NIF", "PT_NIF"),
            ("número de contribuinte", "PT_NIF"),
            ("TAJ szám", "HU_TAJ"),
        ] {
            for value in ["361098650", "361 098 650"] {
                let s = format!("{label}: {value}");
                assert_eq!(typed(&s), (want.to_owned(), Reason::Checksum), "{s}");
            }
        }
        // 471258000059 passes in_.aadhaar and the My Number check
        for (label, want) in [
            ("Aadhaar", "IN_AADHAAR"),
            ("आधार संख्या", "IN_AADHAAR"),
            ("My Number", "JP_MY_NUMBER"),
            ("マイナンバー", "JP_MY_NUMBER"),
            ("個人番号", "JP_MY_NUMBER"),
        ] {
            let s = format!("{label}: 4712 5800 0059");
            assert_eq!(typed(&s), (want.to_owned(), Reason::Checksum), "{s}");
        }
        // 12078513962 passes gr.amka, br.cpf and tr.tckimlik
        for (label, want) in [("ΑΜΚΑ", "GR_AMKA"), ("AMKA", "GR_AMKA"), ("T.C. Kimlik No", "TR_TCKN")] {
            let s = format!("{label}: 12078513962");
            assert_eq!(typed(&s), (want.to_owned(), Reason::Checksum), "{s}");
        }
        // 1507987500213 is an EMŠO of region 50, 1507987710218 a JMBG of region 71: si.emso passes both
        for (s, want) in [
            ("EMŠO: 1507987500213", "SI_EMSO"),
            ("JMBG: 1507987500213", "YU_JMBG"),
            ("EMŠO: 1507987710218", "SI_EMSO"),
            ("JMBG: 1507987710218", "YU_JMBG"),
            ("enotna matična številka občana: 1507987500213", "SI_EMSO"),
        ] {
            assert_eq!(typed(s), (want.to_owned(), Reason::Checksum), "{s}");
        }
    }

    /// The reported cases: each label now gives its own scheme's type.
    #[test]
    fn named_schemes_win_over_the_first_check_that_passes() {
        for (s, want, reason) in [
            // a Luhn-valid number with a first digit ca.sin does not issue (0): typed by its label, not verified
            ("SIN: 047 261 854", "CA_SIN", Reason::Context),
            ("Social Insurance Number: 047-261-854", "CA_SIN", Reason::Context),
            ("SIN: 713 948 529", "CA_SIN", Reason::Checksum),
            ("IRD number: 136-287-141", "NZ_IRD", Reason::Checksum),
            ("IRD no. 136287141", "NZ_IRD", Reason::Checksum),
            ("TFN: 538 194 623", "AU_TFN", Reason::Checksum),
            ("TFN: 123 456 782", "AU_TFN", Reason::Checksum),
            ("Cédula: 402-1975310-6", "DO_CEDULA", Reason::Checksum),
            ("My Number: 6205 1937 4828", "JP_MY_NUMBER", Reason::Checksum),
            ("MY NUMBER: 6205 1937 4828", "JP_MY_NUMBER", Reason::Checksum),
        ] {
            assert_eq!(typed(s), (want.to_owned(), reason), "{s}");
        }
    }

    #[test]
    fn labels_new_to_the_cue_tables_catch_their_values() {
        assert_eq!(typed("VID: 4715 2963 8014 2757").0, "IN_VID");
        assert_eq!(typed("Virtual ID: 4715296380142757").0, "IN_VID");
        assert_eq!(typed("IRD 136287141").0, "NZ_IRD");
        // "VID" without a marker is the Latvian tax office or a USB vendor id, not a label
        assert!(found("Sertifikātu 4715296380142757 izsniedza VID Rīgā.").iter().all(|m| m.0 != "IN_VID"));
        assert!(found("USB VID: 046D, PID: C52B").is_empty());
    }

    /// A label several countries share gives a value that fits none of its checked schemes the label's generic type,
    /// never another country's.
    #[test]
    fn a_shared_label_never_gives_another_countrys_type() {
        for (s, want) in [
            // Algeria's NIF (15 digits), France's NIF / numéro fiscal (13 digits): no check in the engine
            ("NIF: 000216001808337", "TAX_ID"),
            ("NIF : 0123456789211", "TAX_ID"),
            ("Numéro fiscal : 0123456789211", "TAX_ID"),
            // Peru's DNI (8 digits, an optional check digit)
            ("DNI: 45678912", "NATIONAL_ID"),
            ("DNI: 45678912-4", "NATIONAL_ID"),
            // Uruguay's RUT (12 digits)
            ("RUT: 211234560019", "TAX_ID"),
            ("RUT: 21.123456.001.9", "TAX_ID"),
            // a bare "cédula" that is not Dominican; "cédula de ciudadanía" is Colombia's
            ("Cédula: 1020304050", "NATIONAL_ID"),
            ("Cédula de ciudadanía: 1020304050", "CO_CEDULA"),
        ] {
            assert_eq!(typed(s), (want.to_owned(), Reason::Context), "{s}");
        }
        // the schemes the label does name keep their types
        assert_eq!(typed("NIF: 48213067F"), ("ES_DNI".to_owned(), Reason::Checksum));
        assert_eq!(typed("DNI: 48213067F"), ("ES_DNI".to_owned(), Reason::Checksum));
        assert_eq!(typed("NIF: Y3150792J"), ("ES_NIE".to_owned(), Reason::Checksum));
        assert_eq!(typed("RUT 19.362.924-5"), ("CL_RUT".to_owned(), Reason::Checksum));
    }

    #[test]
    fn a_label_types_a_phone_number_only_when_its_scheme_check_passes() {
        assert_eq!(typed("my number: 1234 5678 9018").0, "PHONE", "lower case: the phone phrase");
        assert_eq!(typed("My Number: 0612 3456 7890").0, "PHONE", "the My Number check fails");
    }

    #[test]
    fn a_strong_check_of_another_scheme_stands_unless_the_named_check_passes() {
        // 529.982.247-25 is a CPF (two check digits); "NIF" names no scheme it fits
        assert_eq!(typed("NIF: 529.982.247-25").0, "BR_CPF");
    }
}
