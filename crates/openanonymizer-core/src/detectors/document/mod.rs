//! Vehicle registration plates and the passport / driving-licence numbers the cue binding misses (`LICENSE_PLATE`,
//! PASSPORT, `DRIVER_LICENSE`).
//!
//! - Plates: a plate's shape collides with product codes, room numbers and model names, so a value is masked only
//!   after a plate label ("Kennzeichen", "matrícula", "車両番号" ...) or a vehicle word, and only with the layout of
//!   a national plate (the `[[plate]]` layouts of `rules/document.toml`, after Wikipedia's "Vehicle registration
//!   plates of `<country>`"). Fleets, public transport, press releases and example plates stay, unless a
//!   first-person word makes the vehicle the writer's own.
//! - Passports and driving licences: a document noun, then a value in the same clause, in the next turn of a
//!   dialogue that answers a question naming the document, or in a "number" field of the block the noun heads;
//!   shaped like a document number (6-16 characters, at least 5 digits, at most 5 letters, no lower case).
//! - Tables: a header cell names the column ("rp", "spz", "passport"), then one value per row.
use crate::cues::Cues;
use crate::detectors::context::{sentence, EXAMPLE, FIRST_PERSON};
use crate::detectors::{Detector, Match};
use crate::matching::{Lexicon, Rx};
use crate::rules;
use crate::text::chars::is_digit;
use crate::text::Text;
use std::sync::LazyLock;

mod numbers;
mod plates;
mod tables;

static PASSPORT: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.passport"));
static DRIVING: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.driving"));
static PLATE_LABEL: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.plate_label"));
/// Not a driving or travel document: software, business, fishing licences, a boarding or ski pass.
static NOT_DOCUMENT: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.doc_not"));
/// A value shaped like a document number.
static DOC_VALUE: LazyLock<Rx> = crate::rule!("document.doc_value");
static DATE_IN_VALUE: LazyLock<Rx> = crate::rule!("document.date_in_value");
/// Fleets, public transport, press releases, a driving school's example, software licences.
static PLATE_NEG: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.plate_neg"));

/// The document finder.
#[derive(Debug)]
pub struct Documents;

impl Detector for Documents {
    fn name(&self) -> &'static str {
        "document"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        find(text, &cues.folded, taken)
    }
}

/// Plates, passport and driving-licence numbers in `text` (`folded` is its folded copy); `found` holds the matches
/// of the detectors that ran before.
pub fn find(text: &Text, folded: &Text, found: &[Match]) -> Vec<Match> {
    if !text.chars().iter().any(|&c| is_digit(c)) {
        return vec![];
    }
    let mut out = plates::find(text, folded, found);
    let docs = numbers::find(text, folded, found, &out);
    out.extend(docs);
    if text.as_str().contains([';', '\t', '|']) {
        let rows = tables::find(text, folded, found, &out);
        out.extend(rows);
    }
    out
}

/// The value without its separators.
fn compact(v: &str, separators: &[char]) -> String {
    v.chars().filter(|c| !separators.contains(c)).collect()
}

/// A plate's characters (without spaces, dashes and middle dots).
fn plate_value(v: &str) -> String {
    v.chars().filter(|&c| !(crate::text::chars::is_space(c) || matches!(c, '-' | '·' | '•'))).collect()
}

const DOC_SEPARATORS: [char; 4] = [' ', '-', '/', '.'];

/// Whether `v` has the shape of a document number: 6-16 characters without separators, at least 5 digits, at most
/// 5 letters and 3 separators, not one or two characters repeated, not a date, a Unix time or a round quantity.
fn doc_value_ok(v: &str) -> bool {
    let core: Vec<char> = compact(v, &DOC_SEPARATORS).chars().collect();
    let letters = core.iter().filter(|&&c| crate::text::chars::is_alphabetic(c)).count();
    let digits = core.iter().filter(|&&c| is_digit(c)).count();
    if !(6..=16).contains(&core.len()) || digits < 5 || letters > 5 {
        return false;
    }
    if core.iter().collect::<std::collections::HashSet<_>>().len() <= 2 {
        return false;
    }
    let vt = Text::new(v);
    if DATE_IN_VALUE.find(&vt, 0, vt.len()).is_some() {
        return false;
    }
    if crate::text::chars::all_digits(&core) {
        let unix_time = (core.len() == 10 || core.len() == 13) && core[0] == '1';
        let round = core.len() <= 7 && core.ends_with(&['0', '0', '0']);
        if unix_time || round {
            return false;
        }
    }
    v.chars().filter(|c| DOC_SEPARATORS.contains(c)).count() <= 3
}

/// A fleet, public-transport or press-release sentence, or an example unless the writer says it is theirs.
fn negative_context(text: &Text, folded: &Text, a: usize, b: usize) -> bool {
    let (s, e) = sentence(text, a, b, 200, 120, false);
    if PLATE_NEG.is_match_in(folded, s, e) {
        return true;
    }
    EXAMPLE.is_match_in(folded, s, e) && !FIRST_PERSON.is_match_in(folded, s, e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::Reason;
    use crate::text::fold::fold;

    pub(super) fn run(s: &str) -> Vec<(&'static str, String)> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        find(&t, &f, &[]).into_iter().map(|m| (kind(&m.kind), m.value)).collect()
    }

    fn kind(k: &str) -> &'static str {
        match k {
            "LICENSE_PLATE" => "LICENSE_PLATE",
            "PASSPORT" => "PASSPORT",
            _ => "DRIVER_LICENSE",
        }
    }

    #[test]
    fn document_value_shapes() {
        assert!(doc_value_ok("X4827135") && doc_value_ok("00123/12/1234") && doc_value_ok("MH12 20110012345"));
        assert!(!doc_value_ok("AB1234"), "five digits at least");
        assert!(!doc_value_ok("ABCDEF12345"), "five letters at most");
        assert!(!doc_value_ok("11111111"), "one repeated digit");
        assert!(!doc_value_ok("2024-05-17"), "a date");
        assert!(!doc_value_ok("1749263015"), "a Unix time");
        assert!(!doc_value_ok("4500000"), "a round quantity");
        assert!(!doc_value_ok("1 2 3 4 5 6 7"), "too many separators");
    }

    #[test]
    fn plate_values_drop_their_separators() {
        assert_eq!(plate_value("B-AB 1234"), "BAB1234");
        assert_eq!(plate_value("京A·12345"), "京A12345");
    }

    #[test]
    fn nothing_without_a_digit() {
        assert!(run("Kennzeichen: ABCDEF").is_empty());
    }

    #[test]
    fn a_longer_match_found_before_wins() {
        let s = "Mein Kennzeichen: M-AB 1234";
        let t = Text::new(s);
        let f = Text::from(fold(s));
        assert_eq!(find(&t, &f, &[]).len(), 1);
        let longer = Match::new(5, 27, "ADDRESS", "", Reason::Address);
        assert!(find(&t, &f, &[longer]).is_empty());
    }
}
