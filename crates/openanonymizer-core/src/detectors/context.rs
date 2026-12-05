//! Context shared by the device and document finders: the sentence around a value, the example and first-person
//! word lists, and the overlap tests against the matches found before them (`rules/context.toml`).
use crate::matching::{Lexicon, Rx};
use crate::rules;
use crate::text::Text;
use std::sync::LazyLock;

/// Examples, tests, documentation, emulators, tutorials: a value quoted there belongs to no person.
pub(crate) static EXAMPLE: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("context.example"));
/// First-person words (I, my, me, we, our) in each language.
pub(crate) static FIRST_PERSON: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("context.first_person"));
/// A sentence end: `.`, `!` or `?` after a word of two or more letters, `;`, a line break or a CJK full stop.
static SENT_END: LazyLock<Rx> = LazyLock::new(|| rules::alternation("context.sent_end"));
/// The same without `;`.
static SENT_END_HARD: LazyLock<Rx> = LazyLock::new(|| rules::alternation("context.sent_end_hard"));

/// The bounds of the sentence (or line) around `a..b`, looking at most `before` characters back and `after`
/// characters ahead. A decimal point or a dotted abbreviation ("z. B.", "48.85") does not end a sentence; with
/// `semi` false a semicolon does not either.
pub(crate) fn sentence(t: &Text, a: usize, b: usize, before: usize, after: usize, semi: bool) -> (usize, usize) {
    let rx: &Rx = if semi { &SENT_END } else { &SENT_END_HARD };
    let lo = a.saturating_sub(before);
    let start = rx.find_all(t, lo, a).last().map_or(lo, |m| m.end);
    let hi = t.len().min(b + after);
    let end = rx.find_all(t, b, hi).first().map_or(hi, |m| m.start);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_ends_at_a_stop_after_a_word() {
        let t = Text::new("First one. The value 48.85 is here; then more. Next.");
        let a = t.as_str().find("48.85").unwrap();
        assert_eq!(sentence(&t, a, a + 5, 220, 160, true), (10, 34));
        assert_eq!(sentence(&t, a, a + 5, 220, 160, false), (10, 45));
    }

    #[test]
    fn abbreviations_and_short_windows() {
        let t = Text::new("Siehe z. B. Wert 123 hier");
        assert_eq!(sentence(&t, 17, 20, 220, 160, true), (0, 25), "z. B. does not end a sentence");
        let t = Text::new("abcdefghij 123 klmnop");
        assert_eq!(sentence(&t, 11, 14, 4, 3, true), (7, 17), "the window bounds the sentence");
    }

    #[test]
    fn a_quote_after_a_letter_ends_a_sentence() {
        let t = Text::new("He said \"go\". Value 5");
        assert_eq!(sentence(&t, 20, 21, 220, 160, true).0, 13);
    }

    #[test]
    fn example_and_first_person_words() {
        let t = Text::new("see the example in the docs; my phone");
        assert!(EXAMPLE.is_match_in(&t, 0, 20));
        assert!(FIRST_PERSON.is_match_in(&t, 29, t.len()));
        assert!(!FIRST_PERSON.is_match_in(&t, 0, 28));
    }
}
