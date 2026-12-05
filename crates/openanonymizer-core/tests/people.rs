//! The person finders on realistic synthetic texts (`tests/fixtures/people.json`): forms, letters, e-mails, chats,
//! job ads, company pages, medical-topic articles and code, in several languages.
//!
//! A harmless text gets no `PERSON`, `QUASI_*` or `SPECIAL_*` match beyond the ones listed as `known_masked` (a
//! fictional character in a person-shaped record, a historical person named in running text). A positive text has
//! every value of `masked` covered by some match, and none of `missed`: values the rules do not reach today
//! (lower-case values, chat handles, a common name that is also a specimen name, a name in running text without a
//! given name of the list or a person context). A change that finds one moves it to `masked`.
use openanonymizer_core::{Date, Redactor};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct Case {
    id: String,
    text: String,
    masked: Vec<String>,
    #[serde(default)]
    missed: Vec<String>,
    #[serde(default)]
    known_masked: Option<Vec<String>>,
}

fn cases() -> Vec<Case> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/people.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn redactor() -> Redactor {
    Redactor::builder().quasi(true).special(true).today(Date::new(2026, 1, 15).unwrap()).build()
}

fn is_new(kind: &str) -> bool {
    kind == "PERSON" || kind.starts_with("QUASI_") || kind.starts_with("SPECIAL_")
}

/// Whether every character of the first occurrence of `value` in `text` lies inside a match.
fn covered(text: &str, spans: &[(usize, usize)], value: &str) -> bool {
    let at = text.find(value).unwrap_or_else(|| panic!("{value:?} is not in the text"));
    let start = text[..at].chars().count();
    let end = start + value.chars().count();
    (start..end).all(|i| spans.iter().any(|&(a, b)| a <= i && i < b))
}

#[test]
fn harmless_texts_get_no_person_matches() {
    let r = redactor();
    for c in cases().iter().filter(|c| c.known_masked.is_some()) {
        let found: BTreeSet<String> =
            r.analyze(&c.text).unwrap().matches.into_iter().filter(|m| is_new(&m.kind)).map(|m| m.value).collect();
        let known: BTreeSet<String> = c.known_masked.clone().unwrap_or_default().into_iter().collect();
        assert_eq!(found, known, "{}", c.id);
    }
}

#[test]
fn positive_texts_are_covered_as_recorded() {
    let r = redactor();
    for c in cases().iter().filter(|c| c.known_masked.is_none()) {
        let spans: Vec<(usize, usize)> = r.analyze(&c.text).unwrap().matches.iter().map(|m| (m.start, m.end)).collect();
        for v in &c.masked {
            assert!(covered(&c.text, &spans, v), "{}: {v:?} is not masked", c.id);
        }
        for v in &c.missed {
            assert!(!covered(&c.text, &spans, v), "{}: {v:?} is masked now: move it to `masked`", c.id);
        }
    }
}

#[test]
fn names_are_on_and_the_categories_off_by_default() {
    let text = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
    let kinds = |r: &Redactor| r.analyze(text).unwrap().matches.into_iter().map(|m| m.kind).collect::<Vec<_>>();
    assert_eq!(kinds(&Redactor::new()), ["PERSON"]);
    assert_eq!(kinds(&redactor()), ["PERSON", "QUASI_AGE", "SPECIAL_HEALTH"]);
    assert!(kinds(&Redactor::builder().names(false).build()).is_empty());
    let r = Redactor::builder().names(false).quasi(true).special(true).build();
    assert_eq!(
        kinds(&r),
        ["QUASI_AGE", "SPECIAL_HEALTH"],
        "the categories still need the name label, not the PERSON match"
    );
}

#[test]
fn placeholders_of_the_new_types() {
    let text = "Dear Anna Berg,\n\nthanks for the call.\n\nKind regards,\nJonas Weber\nCc: Anna Berg";
    let out = Redactor::new().redact(text).unwrap();
    assert_eq!(out.text, "Dear <PERSON_1>,\n\nthanks for the call.\n\nKind regards,\n<PERSON_2>\nCc: <PERSON_1>");
    let keyed = Redactor::builder().placeholder_key(b"a synthetic key").build().redact(text).unwrap().text;
    let again =
        Redactor::builder().placeholder_key(b"a synthetic key").build().redact("Hi Anna Berg,\nok").unwrap().text;
    let tag = keyed.split("Dear ").nth(1).and_then(|s| s.split(',').next()).unwrap().to_owned();
    assert!(tag.starts_with("<PERSON_") && tag.len() == "<PERSON_>".len() + 12, "{tag}");
    assert!(again.contains(&tag), "the same name gets the same keyed placeholder: {again}");
    for m in out.matches {
        assert_eq!(m.reason.as_str(), "context");
    }
}

/// A judge that scores every input as not personal: Full mode without a model.
#[derive(Debug)]
struct NeverPersonal;

impl openanonymizer_core::Scorer for NeverPersonal {
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, openanonymizer_core::Error> {
        Ok(vec![0.0; inputs.len()])
    }
}

#[test]
fn the_person_finders_run_in_every_mode() {
    use openanonymizer_core::Mode;
    let text = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
    for mode in [Mode::Fast, Mode::Full] {
        let judge: std::sync::Arc<dyn openanonymizer_core::Scorer> = std::sync::Arc::new(NeverPersonal);
        let b = Redactor::builder().mode(mode).judge(judge).today(Date::new(2026, 1, 15).unwrap());
        let kinds = |b: openanonymizer_core::RedactorBuilder| {
            b.try_build().unwrap().analyze(text).unwrap().matches.into_iter().map(|m| m.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds(b.clone()), ["PERSON"], "{mode:?}");
        assert_eq!(kinds(b.clone().quasi(true).special(true)), ["PERSON", "QUASI_AGE", "SPECIAL_HEALTH"], "{mode:?}");
        assert!(kinds(b.names(false)).is_empty(), "{mode:?}");
    }
}
