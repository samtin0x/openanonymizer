//! Payment card numbers: the Luhn and issuer check of a typed card, card numbers bound to a cue, and labelled card
//! numbers that fail the Luhn check (`CARD_UNVERIFIED`).

use crate::cues::{Cue, Cues};
use crate::detectors::identity::acronym::label_gap;
use crate::detectors::identity::TIGHT;
use crate::detectors::Detector;
use crate::detectors::{Match, Reason, SpanIndex};
use crate::matching::{Rx, Split};
use crate::rule;
use crate::text::chars::{self, is_digit};
use crate::text::Text;
use openanonymizer_stdnum::custom as validators;
use std::collections::HashSet;
use std::sync::LazyLock;

static SHAPE: LazyLock<Rx> = rule!("card.shape");
static IIN: LazyLock<Rx> = rule!("card.iin");
/// Card words: payment card nouns, card schemes and credit / debit words.
pub(crate) static CARD_WORD: LazyLock<Split> =
    LazyLock::new(|| Split::of_rules("card.card_word", "card.card_word_other"));
static NONPAY_MORE: LazyLock<Rx> = rule!("card.nonpay_more");
static BARE_CARD: LazyLock<Rx> = rule!("card.bare_card");
static CARD_QUAL: LazyLock<Rx> = rule!("card.card_qual");
static CARD_NO_BEFORE: LazyLock<Rx> = rule!("card.card_no_before");
pub static NONPAY: LazyLock<Rx> = rule!("card.nonpay");
static NUM_IN_GAP: LazyLock<Rx> = rule!("card.num_in_gap");

fn card_word(f: &Text, a: usize, b: usize) -> bool {
    if CARD_WORD.find_all(f, a.saturating_sub(40), a).iter().any(|m| m.end <= a) {
        return true;
    }
    CARD_WORD.find(f, b, (b + 20).min(f.len())).is_some()
}

pub fn unverified_cards(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    if text.chars().iter().filter(|&&c| is_digit(c)).count() < 13 {
        return vec![];
    }
    let f = &cues.folded;
    let taken = SpanIndex::new(taken.iter().map(|t| (t.start, t.end)));
    let mut out = vec![];
    for found in SHAPE.find_all(text, 0, text.len()) {
        let (a, b) = (found.start, found.end);
        let digits: String = text.slice(a, b).iter().filter(|&&c| chars::is_decimal(c)).collect();
        let n = digits.chars().count();
        let dt = Text::new(&digits);
        let distinct: HashSet<char> = digits.chars().collect();
        if !(13..=19).contains(&n) || IIN.find_anchored(&dt, 0, dt.len()).is_none() || distinct.len() <= 2 {
            continue;
        }
        if taken.covers(a, b) {
            continue;
        }
        if card_verified(&digits) {
            continue;
        }
        let (lo, hi) = (a.saturating_sub(60), (b + 20).min(f.len()));
        if !card_word(f, a, b) || NONPAY.find(f, lo, hi).is_some() || NONPAY_MORE.find(f, lo, hi).is_some() {
            continue;
        }
        out.push(Match::new(a, b, "CARD_UNVERIFIED", text.sub(a, b), Reason::Context));
    }
    out
}

/// Labelled card numbers that fail the Luhn check ([`unverified_cards`]).
#[derive(Debug)]
pub struct UnverifiedCards;

impl Detector for UnverifiedCards {
    fn name(&self) -> &'static str {
        "cards"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        unverified_cards(text, cues, taken)
    }
}

#[must_use]
pub fn card_verified(d: &str) -> bool {
    chars::all_digits(d.chars())
        && (12..=19).contains(&d.chars().count())
        && d.starts_with(['1', '2', '3', '4', '5', '6'])
        && validators::luhn(d)
}

pub(crate) fn cue_card(f: &Text, cue: &Cue, a: usize, value: &str) -> Option<&'static str> {
    if card_verified(value) {
        return Some("CARD");
    }
    let (mut end, mut label) = (cue.end, BARE_CARD.find_exact(f, cue.start, cue.end).is_none());
    if let Some(q) = CARD_QUAL.find_anchored(f, end, f.len()) {
        end = q.end;
        label = true;
    }
    label = label || CARD_NO_BEFORE.find(f, cue.start.saturating_sub(30), cue.start).is_some();
    if !(label || validators::card_layout(value))
        || !(a >= end && a - end <= 48)
        || NONPAY.find(f, cue.start.saturating_sub(30), a).is_some()
    {
        return None;
    }
    if TIGHT.find_exact(f, end, a).is_some() {
        return Some("CARD_UNVERIFIED");
    }
    if (12..=19).contains(&value.chars().count()) && label_gap(f, end, a) && NUM_IN_GAP.find(f, end, a).is_none() {
        Some("CARD_UNVERIFIED")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(s: &str) -> Vec<(usize, usize, String)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        unverified_cards(&t, &cues, &[]).into_iter().map(|m| (m.start, m.end, m.value)).collect()
    }

    // 4917 7320 5146 1285 passes the Luhn check; ...1286 is its failing twin (synthetic numbers).

    #[test]
    fn a_labelled_number_that_fails_luhn_is_unverified() {
        assert_eq!(find("card number 4917 7320 5146 1286"), [(12, 31, "4917 7320 5146 1286".to_owned())]);
        assert_eq!(find("Kreditkarte 4917732051461286"), [(12, 28, "4917732051461286".to_owned())]);
        assert_eq!(find("4917 7320 5146 1286 is my card").len(), 1, "the card word may follow");
    }

    #[test]
    fn a_number_that_passes_luhn_is_left_to_the_typed_finder() {
        assert!(find("card 4917 7320 5146 1285").is_empty());
        assert!(card_verified("4917732051461285"));
        assert!(!card_verified("4917732051461286"));
    }

    #[test]
    fn no_card_word_no_finding() {
        assert!(find("number 4917 7320 5146 1286").is_empty());
    }

    #[test]
    fn shape_vetoes() {
        assert!(find("card 4917 7320 5146").is_empty(), "fewer than 13 digits");
        assert!(find("card 1234 7320 5146 1286").is_empty(), "no card issuer prefix");
        assert!(find("credit card 4444 4444 4444 4448").is_empty(), "two distinct digits");
    }

    #[test]
    fn non_payment_cards_are_vetoed() {
        assert!(find("gift card 4917 7320 5146 1286").is_empty());
        assert!(find("loyalty card 4917 7320 5146 1286").is_empty());
    }

    #[test]
    fn a_span_already_taken_is_skipped() {
        let s = "card number 4917 7320 5146 1286";
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        let taken = [Match::new(10, 31, "X", "", Reason::Checksum)];
        assert!(unverified_cards(&t, &cues, &taken).is_empty());
    }

    #[test]
    fn card_verified_needs_luhn_length_and_an_issuer_digit() {
        assert!(card_verified("4917732051461285"));
        assert!(!card_verified("4917732051461286"), "Luhn");
        assert!(!card_verified("49177320514"), "too short");
        assert!(!card_verified("9917732051461289"), "no issuer starts with 9");
        assert!(!card_verified("4917 7320 5146 1285"), "digits only");
    }
}
