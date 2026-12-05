//! Special categories of personal data (opt-in): the values of labelled fields about health (diagnosis, medical
//! history, allergies), religion, ethnic origin, criminal record, political or trade-union membership and genetic
//! or biometric data, in a text that names a person (a name found by the person finder's rules, or a personal
//! identifier). Types `SPECIAL_HEALTH`, `SPECIAL_RELIGION`, `SPECIAL_ETHNICITY`, `SPECIAL_CRIMINAL`,
//! `SPECIAL_POLITICS` and `SPECIAL_BIOMETRIC`.
//!
//! The value runs to the end of its line or to the next `label:` on it, up to 25 words. The label families are in
//! `rules/special.toml`.
use crate::cues::Cues;
use crate::detectors::person::{category_matches, placeholder_value, words, Field, Group, Kind, Name};
use crate::detectors::quasi::only_labels;
use crate::detectors::{Detector, Match};
use crate::text::Text;

/// The type prefix of the special categories.
pub const PREFIX: &str = "SPECIAL_";

/// The start of the next field on the line inside `a..b`: a separator (`;`, `|`, a tab, ` – `, `, `), then a label
/// of up to 31 characters starting with a letter and ending with a colon.
fn next_label(ch: &[char], a: usize, b: usize) -> Option<usize> {
    (a..b).find(|&i| {
        let sep = match ch[i] {
            ';' | '|' | '\t' => 1,
            ',' if ch.get(i + 1).is_some_and(|c| c.is_whitespace()) => 2,
            c if c.is_whitespace() && i + 2 < b && "–—".contains(ch[i + 1]) && ch[i + 2].is_whitespace() => 3,
            _ => 0,
        };
        if sep == 0 {
            return false;
        }
        let s = (i + sep..b).find(|&k| !ch[k].is_whitespace()).unwrap_or(b);
        if s >= b || !ch[s].is_alphabetic() {
            return false;
        }
        (s + 1..b.min(s + 32)).take_while(|&k| !"\n;|".contains(ch[k])).any(|k| ch[k] == ':' || ch[k] == '：')
    })
}

/// The value of a special-category field: to the end of its line (an inline field) or field, or to the next label
/// on the line.
pub(crate) fn value(text: &Text, f: &Field, _key: &str) -> Option<(usize, usize)> {
    let ch = text.chars();
    let mut end = if f.kind == Kind::Inline { f.line_end } else { f.end };
    if let Some(n) = next_label(ch, f.start, end) {
        end = n;
    }
    let v = text.sub(f.start, end).trim_end_matches([' ', '.', ';', ',']);
    if v.trim().is_empty() || placeholder_value(v) || words(v).count() > 25 || only_labels(v, Group::Special) {
        return None;
    }
    Some((f.start, f.start + v.chars().count()))
}

fn none(_: &Text, _: &[Name]) -> Vec<(usize, usize, &'static str)> {
    vec![]
}

/// The special-category finder (opt-in: [`RedactorBuilder::special`](crate::RedactorBuilder::special)).
#[derive(Debug)]
pub struct Special;

impl Detector for Special {
    fn name(&self) -> &'static str {
        "special"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        if !cues.categories().special {
            return vec![];
        }
        category_matches(text, cues, taken, (Group::Special, PREFIX), value, none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_stops_at_the_next_label() {
        let ch: Vec<char> = "asthma, penicillin allergy; Religion: none".chars().collect();
        assert_eq!(next_label(&ch, 0, ch.len()), Some(26));
        let ch: Vec<char> = "asthma, penicillin allergy".chars().collect();
        assert_eq!(next_label(&ch, 0, ch.len()), None);
    }
}
