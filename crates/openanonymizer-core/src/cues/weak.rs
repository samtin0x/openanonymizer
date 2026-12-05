//! Weak cues: short acronyms and ordinary words that count as a cue only in capitals or before a number marker.

use crate::matching::Rx;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use crate::{rule, rx};
use openanonymizer_stdnum::custom::{acronym_check_on, acronym_spec};
use openanonymizer_stdnum::Date;
use std::collections::HashSet;
use std::sync::LazyLock;

static ACRO_VALUE: LazyLock<Rx> = rule!("cues.acro_value");
static PASSPORT_VALUE: LazyLock<Rx> = rule!("cues.passport_value");
static MARKER: LazyLock<Rx> = rule!("cues.marker");
/// The number marker a short label needs: a colon or sign, or a number word / abbreviation ("n.º", "br.", "nr").
static SHORT_LABEL_MARKER: LazyLock<Rx> = rule!("cues.marker_r2");
static ASSIGN: LazyLock<Rx> = rule!("cues.assign");
static OP_LABEL: LazyLock<Rx> = rule!("cues.op_label");
static MARKER_CC: LazyLock<Rx> = rx!(r"[\s\x1c-\x1f]*n\.?[º°]");
static NON_DIGIT: LazyLock<Rx> = rx!(r"\D");
static WEAK_WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.weak_words"));
pub(crate) static UPPER_ONLY: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.upper_only"));
static MARKER_ONLY: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.marker_only"));
static LOWER_LABELS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.lower_labels"));
static NAME_WORDS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.name_words"));
static VALUE_AFTER: LazyLock<Rx> = rx!(r"[ \t]*\d");

pub fn non_digits_removed(t: &str) -> String {
    NON_DIGIT.replace_all(t, "")
}

/// A short Latin acronym (or an ordinary word like "pass") counts only in capitals or before a marker.
pub(crate) fn weak_ok(text: &Text, folded: &Text, start: usize, end: usize, today: Date) -> bool {
    let word = folded.sub(start, end).to_string();
    let letters: Vec<char> = text.slice(start, end).iter().copied().filter(|&c| chars::is_alphabetic(c)).collect();
    if letters.len() > 3 && !WEAK_WORDS.contains(&word) {
        return true;
    }
    if !text.is_empty() && end < text.len() - 1 && "-/".contains(text.ch(end)) {
        let n = text.ch(end + 1);
        if chars::is_digit(n) || chars::is_upper(n) {
            return false;
        }
    }
    let upper = letters.iter().all(|&c| chars::is_upper(c));
    if MARKER_ONLY.contains(&word) {
        if word != "cc" {
            return (upper || word.contains('.'))
                && SHORT_LABEL_MARKER.find_anchored(folded, end, folded.len()).is_some();
        }
        if ASSIGN.find_anchored(folded, end, folded.len()).is_some() {
            return true;
        }
        let sub = Text::new(folded.sub(end, end + 6));
        return MARKER_CC.find_anchored(&sub, 0, sub.len()).is_some();
    }
    let wt = Text::new(&word);
    if OP_LABEL.find_exact(&wt, 0, wt.len()).is_some() {
        return text.sub(start, end).contains("OP");
    }
    if UPPER_ONLY.contains(&word.replace('.', "")) || UPPER_ONLY.contains(&word) {
        return upper || ASSIGN.find_anchored(folded, end, folded.len()).is_some();
    }
    if letters.len() <= 3 && upper {
        return true;
    }
    if LOWER_LABELS.contains(&word) && ACRO_VALUE.find_anchored(text, end, text.len()).is_some() {
        return true;
    }
    if WEAK_WORDS.contains(&word)
        && (PASSPORT_VALUE.find_anchored(text, end, text.len()).is_some() || !text.sub(start, end).is_ascii())
    {
        return true;
    }
    if acronym_spec(&word).is_some() {
        if let Some(value) = ACRO_VALUE.find_anchored(text, end, text.len()) {
            let (a, b) = value.group(1).expect("the acronym value rule always captures the value");
            if acronym_check_on(&word, &non_digits_removed(text.sub(a, b)), today) == Some(true) {
                return true;
            }
        }
    }
    MARKER.find_anchored(folded, end, folded.len()).is_some()
}

/// A cue word that is also a given name ("Rut", the Chilean RUT and an Icelandic first name) counts in capitals,
/// in lower case, or written as a name only when it is a label: a number marker or a value right after it.
pub(crate) fn name_word_ok(text: &Text, folded: &Text, start: usize, end: usize) -> bool {
    if !NAME_WORDS.contains(folded.sub(start, end)) {
        return true;
    }
    let letters: Vec<char> = text.slice(start, end).iter().copied().filter(|&c| chars::is_alphabetic(c)).collect();
    let name = letters.first().is_some_and(|&c| chars::is_upper(c)) && !letters.iter().all(|&c| chars::is_upper(c));
    !name
        || MARKER.find_anchored(folded, end, folded.len()).is_some()
        || VALUE_AFTER.find_anchored(text, end, text.len()).is_some()
}

#[cfg(test)]
mod tests {
    use crate::cues::Cues;
    use crate::text::Text;
    use crate::Redactor;

    fn kinds(s: &str) -> Vec<String> {
        let t = Text::new(s);
        Cues::new(&t, (2026, 11, 30), false).items.iter().map(|c| c.kind.to_string()).collect()
    }

    #[test]
    fn a_name_word_is_a_cue_only_as_a_label() {
        // "Rut" is the Chilean RUT and an Icelandic first name
        for s in
            ["Rut: 12.345.678-5", "Rut 12.345.678-5", "RUT 12.345.678-5", "mi rut es 12.345.678-5", "Rut n° 12345678-5"]
        {
            assert_eq!(kinds(s), ["CL_RUT"], "{s:?}");
        }
        for s in ["Leigjandi: Rut Jónsdóttir, kt. 2306901389", "Börn: Rut Jónsdóttir, sjö ára"] {
            assert!(kinds(s).iter().all(|k| k != "CL_RUT"), "{s:?}");
        }
    }

    #[test]
    fn a_first_name_does_not_label_the_number_after_it() {
        let found = Redactor::new().analyze("Börn: Rut Jónsdóttir, sjö ára. Málsnúmer: 2025-117304").unwrap();
        assert!(found.matches.iter().all(|m| m.value != "2025-117304"), "{:?}", found.matches);
    }
}
