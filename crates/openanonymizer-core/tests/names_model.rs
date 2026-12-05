//! The name tagger of Full mode on hand-written texts (`tests/fixtures/names_model.json`): names in prose
//! and lower-case chat, inverted names and particles, organisations, streets named after people, product names,
//! places, common words, and eight other languages. No text comes from an evaluation set.
//!
//! Each case lists the `persons` and `orgs` a good model helps mask (covered by matches of any type: a rule may
//! have found them first), and the values the tagger must `not` mask as a name. Cases marked `vetoed` hold only
//! values the engine itself keeps from the tagger (street names, e-mail addresses, URLs, identifiers), whatever the
//! model says.
//!
//! [`fixtures_are_well_formed`] always runs. [`the_model_on_the_fixtures`] needs a judge model with a tagger, so it
//! is ignored by default; run it where the model is (never on a laptop without one):
//!
//! ```text
//! OPENANONYMIZER_JUDGE_DIR=/models/judge ORT_DYLIB_PATH=/opt/ort/libonnxruntime.so \
//!   cargo test -p openanonymizer-core --features model --test names_model -- --ignored --nocapture
//! ```
//!
//! It prints every miss and every name it masks wrongly, and fails only on a `vetoed` case: the recall and
//! precision of a model are measured on the evaluation sets, not asserted here.
use openanonymizer_core::{Date, Match, Mode, NamesModel, Reason, Redactor};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
struct Case {
    id: String,
    text: String,
    persons: Vec<String>,
    #[serde(default)]
    orgs: Vec<String>,
    #[serde(default)]
    not: Vec<String>,
    #[serde(default)]
    vetoed: bool,
}

fn cases() -> Vec<Case> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/names_model.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The code-point span of the first occurrence of `value` in `text`.
fn span(text: &str, value: &str) -> (usize, usize) {
    let byte = text.find(value).unwrap_or_else(|| panic!("{value:?} is not in {text:?}"));
    let start = text[..byte].chars().count();
    (start, start + value.chars().count())
}

/// Whether every character of `a..b` but white space and commas lies in some match.
fn covered(text: &str, ms: &[Match], (a, b): (usize, usize)) -> bool {
    text.chars()
        .enumerate()
        .skip(a)
        .take(b - a)
        .all(|(i, c)| c.is_whitespace() || c == ',' || ms.iter().any(|m| m.start <= i && i < m.end))
}

/// A match of the name tagger: a person or an organisation the model found.
fn tagged(m: &Match) -> bool {
    m.reason == Reason::Model && (m.kind == "PERSON" || m.kind == "ORGANIZATION")
}

#[test]
fn fixtures_are_well_formed() {
    let cases = cases();
    assert!(cases.len() >= 40, "{} cases", cases.len());
    let ids: BTreeSet<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), cases.len(), "ids are unique");
    for c in &cases {
        for v in c.persons.iter().chain(&c.orgs).chain(&c.not) {
            span(&c.text, v);
        }
        assert!(!c.vetoed || (c.persons.is_empty() && c.orgs.is_empty()), "{}: a vetoed case expects no name", c.id);
    }
}

#[test]
#[ignore = "needs a judge model with a tagger (OPENANONYMIZER_JUDGE_DIR) and the `model` feature"]
fn the_model_on_the_fixtures() {
    let today = Date::new(2026, 1, 15).unwrap();
    let r = Redactor::builder()
        .mode(Mode::Full)
        .names_model(NamesModel::Always)
        .today(today)
        .try_build()
        .expect("a judge model");
    let (mut hits, mut wanted, mut wrong) = (0, 0, 0);
    let mut vetoes = vec![];
    for c in cases() {
        let ms = r.analyze(&c.text).unwrap().matches;
        let model: Vec<Match> = ms.iter().filter(|m| tagged(m)).cloned().collect();
        for v in c.persons.iter().chain(&c.orgs) {
            wanted += 1;
            if covered(&c.text, &ms, span(&c.text, v)) {
                hits += 1;
            } else {
                println!("{:24} missed {v:?}", c.id);
            }
        }
        for v in &c.not {
            let (a, b) = span(&c.text, v);
            if let Some(m) = model.iter().find(|m| m.start < b && a < m.end) {
                wrong += 1;
                println!("{:24} masked {v:?} as {} {:?}", c.id, m.kind, m.value);
                if c.vetoed {
                    vetoes.push(format!("{}: {v:?}", c.id));
                }
            }
        }
        if c.vetoed && !model.is_empty() {
            vetoes.extend(model.iter().map(|m| format!("{}: {} {:?}", c.id, m.kind, m.value)));
        }
    }
    println!("found {hits} of {wanted} names; {wrong} values masked that should not be");
    assert!(vetoes.is_empty(), "the engine let the model mask: {vetoes:?}");
}
