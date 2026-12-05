//! Quasi-identifiers (opt-in): values that single a person out in combination, taken only from labelled fields of a
//! text that names a person (a name found by the person finder's rules, or a personal identifier).
//!
//! - `QUASI_AGE`: an age field (0-120, an optional unit), and an age right after a labelled or speaking person's
//!   name ("Barnet: Niklas Sjöberg, 10 år", "Erika Hodžić (29)");
//! - `QUASI_GENDER`: a sex or gender field, and a gender word after such a name;
//! - `QUASI_NATIONALITY`, `QUASI_OCCUPATION` and `QUASI_PLACE` (city, place of birth or residence): short values
//!   of their fields.
//!
//! A field about a population ("median age", "% female") is not a person's, and a value that is itself a label is
//! an empty form. The label families are in `rules/quasi.toml`.
use crate::cues::Cues;
use crate::detectors::person::vocab::{is_han, is_unspaced, is_word_char};
use crate::detectors::person::{
    category_matches, placeholder_value, words, Field, Group, Label, Name, Source, LABELS, MASKS,
};
use crate::detectors::words::{fold_prefix, fold_word, Words};
use crate::detectors::{Detector, Match};
use crate::rules;
use crate::text::chars::parse_decimal;
use crate::text::Text;
use std::sync::LazyLock;

/// The type prefix of the quasi-identifiers.
pub const PREFIX: &str = "QUASI_";

struct Lists {
    /// Units after an age ("years", "Jahre", "ans", "歳"), folded, longest first.
    age_units: Vec<Vec<char>>,
    /// Words of a gender ("female", "männlich", "男").
    genders: Words,
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    let mut age_units: Vec<Vec<char>> =
        rules::words::<Vec<String>>("quasi.age_units").iter().map(|u| fold_word(u.trim()).chars().collect()).collect();
    age_units.sort_by_key(|u| std::cmp::Reverse(u.len()));
    age_units.dedup();
    Lists { age_units, genders: Words::load_list("quasi.gender_words") }
});

/// The most words of a value, per family.
fn max_words(key: &str) -> usize {
    match key {
        "age" | "gender" => 3,
        "nationality" | "place" => 4,
        _ => 6,
    }
}

/// Whether every word of `v` is a label word of `group`: the value is the next label of an empty form.
pub(crate) fn only_labels(v: &str, group: Group) -> bool {
    let mask = match group {
        Group::Special => MASKS.special,
        _ => MASKS.quasi,
    };
    let mut ws = words(v).peekable();
    ws.peek().is_some() && ws.all(|w| LABELS.matching(&Label::new(w)) & mask != 0)
}

/// The oldest age a value is taken as.
const MAX_AGE: i64 = 120;

/// Whether a run of digits is an age: 1 to 3 digits, at most [`MAX_AGE`].
fn age_number(digits: &str) -> bool {
    (1..=3).contains(&digits.chars().count()) && parse_decimal(digits).is_some_and(|x| x <= MAX_AGE)
}

/// An age: 1 to 3 digits up to 120, optionally a unit word or two ("34", "45 Jahre", "22 वर्ष", "63 l."), no
/// decimals.
fn age(v: &str) -> bool {
    let digits: String = v.chars().take_while(|c| c.is_numeric()).collect();
    if !age_number(&digits) {
        return false;
    }
    let ch: Vec<char> = v.chars().collect();
    if ch.windows(3).any(|w| w[0].is_numeric() && ".,".contains(w[1]) && w[2].is_numeric()) {
        return false;
    }
    let rest: Vec<&str> = v[digits.len()..].split_whitespace().collect();
    let unit_ok = |w: &str, max: usize| {
        let w = w.strip_suffix('.').unwrap_or(w);
        let n = w.chars().count();
        (1..=max).contains(&n) && !w.chars().any(|c| c.is_whitespace() || c.is_numeric() || ".,".contains(c))
    };
    match rest.as_slice() {
        [] => true,
        [u] => unit_ok(u, 12),
        [u, w] => unit_ok(u, 12) && unit_ok(w, 8) && !w.ends_with('.'),
        _ => false,
    }
}

/// The value of a quasi-identifier field of family `key`, without trailing punctuation.
pub(crate) fn value(text: &Text, f: &Field, key: &str) -> Option<(usize, usize)> {
    let raw = text.sub(f.start, f.end);
    let v = raw.trim_end_matches([' ', '.', ';', ',']);
    if v.trim().is_empty() || placeholder_value(v) {
        return None;
    }
    let span = Some((f.start, f.start + v.chars().count()));
    if key == "age" {
        return if age(v) { span } else { None };
    }
    let has_digit = |s: &str| s.chars().any(char::is_numeric);
    if key == "place" {
        let rest = v.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '-');
        if rest.is_empty()
            || has_digit(rest)
            || !(rest.chars().next().is_some_and(char::is_uppercase) || v.chars().any(is_han))
        {
            return None;
        }
    } else if has_digit(v) {
        return None;
    }
    if words(v).count() > max_words(key) || v.chars().count() > 60 || v.contains('@') || only_labels(v, Group::Quasi) {
        return None;
    }
    span
}

/// The end of an age with its unit at the start of `seg`: "10 år", "aged 45", "45-year-old" is not one.
fn age_with_unit(seg: &[char]) -> Option<usize> {
    let lower: String = seg.iter().collect::<String>().to_lowercase();
    let skip = ["aged ", "age ", "âgée de ", "âgé de ", "im alter von "]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map_or(0, |p| p.chars().count());
    let n = seg[skip..].iter().take_while(|c| c.is_numeric()).count();
    if !age_number(&seg[skip..skip + n].iter().collect::<String>()) {
        return None;
    }
    let mut i = skip + n;
    if seg.get(i) == Some(&' ') {
        i += 1;
    }
    LISTS.age_units.iter().find_map(|u| {
        let e = fold_prefix(seg, i, seg.len(), u)?;
        (u.iter().any(|&c| is_unspaced(c)) || seg.get(e).is_none_or(|&c| !is_word_char(c))).then_some(e)
    })
}

/// An age or gender in the rest of a person's line: "Niklas Sjöberg, 10 år, årskurs 4", "Erika Hodžić (29)",
/// "Ola Moe, male".
fn tail(text: &Text, name: &Name) -> Vec<(usize, usize, &'static str)> {
    let ch = text.chars();
    let (e, le) = (name.end, text.line_end(name.end));
    let mut out = vec![];
    let lead = (e..le).take_while(|&i| ch[i].is_whitespace()).count();
    if ch.get(e + lead) == Some(&'(') {
        let s = e + lead + 1;
        let n = (s..le).take_while(|&i| ch[i].is_numeric()).count();
        let close = (s + n..le.min(s + n + 9)).find(|&i| ch[i] == ')');
        let unit_ok = close.is_some_and(|c| ch[s + n..c].iter().all(|x| x.is_alphabetic() || *x == '.' || *x == ' '));
        if unit_ok && age_number(text.sub(s, s + n)) {
            out.push((s, close.unwrap_or(s + n), "QUASI_AGE"));
        }
    }
    let seps = ",;·•–—|";
    let mut i = e;
    while i < le && i - e <= 120 {
        if !seps.contains(ch[i]) {
            i += 1;
            continue;
        }
        let s = (i + 1..le).find(|&k| !ch[k].is_whitespace()).unwrap_or(le);
        let end = (s..le.min(s + 40)).find(|&k| seps.contains(ch[k])).unwrap_or(le.min(s + 40));
        let seg = &ch[s..end];
        let v: String = seg.iter().collect::<String>().trim_end().trim_end_matches('.').to_owned();
        if let Some(n) = age_with_unit(seg) {
            out.push((s, s + n, "QUASI_AGE"));
        } else if v.chars().count() > 1 && LISTS.genders.has(&fold_word(&v)) {
            out.push((s, s + v.chars().count(), "QUASI_GENDER"));
        }
        i = end.max(i + 1);
    }
    out
}

fn tails(text: &Text, names: &[Name]) -> Vec<(usize, usize, &'static str)> {
    names.iter().filter(|n| matches!(n.source, Source::Field | Source::Speaker)).flat_map(|n| tail(text, n)).collect()
}

/// The quasi-identifier finder (opt-in: [`RedactorBuilder::quasi`](crate::RedactorBuilder::quasi)).
#[derive(Debug)]
pub struct Quasi;

impl Detector for Quasi {
    fn name(&self) -> &'static str {
        "quasi"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        if !cues.categories().quasi {
            return vec![];
        }
        category_matches(text, cues, taken, (Group::Quasi, PREFIX), value, tails)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages() {
        for v in ["34", "45 Jahre", "22 वर्ष", "63 l.", "7 years old"] {
            assert!(age(v), "{v}");
        }
        for v in ["121", "3.5", "1990", "12-14", "34 kg of rice"] {
            assert!(!age(v), "{v}");
        }
    }

    #[test]
    fn ages_with_units() {
        let at = |s: &str| age_with_unit(&s.chars().collect::<Vec<_>>());
        assert_eq!(at("10 år, årskurs 4"), Some(5));
        assert_eq!(at("aged 45 years"), Some(13));
        assert_eq!(at("45 Jahre"), Some(8));
        assert_eq!(at("45 Jahrestage"), None);
        assert_eq!(at("1500 years"), None);
    }
}
