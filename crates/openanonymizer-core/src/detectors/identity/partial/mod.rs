//! Partly disclosed values: "**** **** **** 6038", "731.***.**-42", "Visa ending 6038", "`card_last4=2958`".
//!
//! A card tail or the last digits of a national ID identify a person together with a name (they are what support
//! desks ask for), so they are reported as `<KIND>_PARTIAL` (`CARD_PARTIAL`, `ID_PARTIAL`, `PHONE_PARTIAL`,
//! `ACCOUNT_PARTIAL`, or the kind of the nearest cue). [`partials`] has three parts:
//!
//! 1. mask runs: digits, separators and mask characters (`*` and its bullet / fullwidth variants, `X` / `x`
//!    groups, `###`, an ellipsis) with at least two adjacent mask characters and a digit. A layout that says what
//!    the value is (a 4x4 card, a `+CC` phone, an SSN) is enough on its own; otherwise a kind cue, a "masked"
//!    word, a last-N phrase or a partial-value field name must stand within 60 characters before it, in the same
//!    field, or just after it;
//! 2. last-N phrases ("ending in", "termina em", "endet auf", "末四碼", "끝자리") followed by 2-6 digits, with a kind
//!    cue or a card scheme in the same sentence;
//! 3. partial-value field names ("`card_last4`", "`ssn_last_four`", "`kortnummer_siste_fire`") followed by 2-6 digits.
//!
//! A run with at most two loose digits next to a password or rating word ("***** 5/5", "**** 3 Sterne") is a
//! rating or a password field; a card tail is four (Amex: five) digits after a payment card word, not a deck,
//! memory, loyalty or boarding card; a 19xx / 20xx tail of a card or account needs "last four digits" wording; a
//! unit, count or currency after the digits rejects them.
//!
//! [`labelled_partials`] adds masked runs and "ends in" tails next to an ID, account or card label that the
//! first pass did not type.

mod context;
mod labelled;
mod mask;
mod tails;

use crate::cues::Cues;
use crate::detectors::{Match, Reason};
use crate::text::chars::is_digit;
use crate::text::Text;
use context::{payment_card, rating_or_password, Context, PHRASES};
use mask::{few_digits, loose_tail, shape, Run, HAS_MASK};

pub use labelled::labelled_partials;

/// How far before a mask run its context may end.
const CONTEXT_BEFORE: usize = 60;
/// How far before a last-N phrase its context may end.
const LAST_BEFORE: usize = 80;
/// How far back a four-digit tail right after its phrase may find a card mentioned a turn earlier.
const LAST_FAR: usize = 200;
/// How far after a value its context may start.
const AFTER: usize = 25;
/// Context kinds that say a value is partial but not what it is.
const GENERIC: [&str; 3] = ["LAST", "KEY", "MASKED"];

/// Partly disclosed identifiers, cards, phones and accounts in `text` (ASCII digits already).
pub fn partials(text: &Text, cues: &Cues) -> Vec<Match> {
    if !text.chars().iter().any(|&c| is_digit(c)) {
        return vec![];
    }
    let f = &cues.folded;
    let phrases = PHRASES.find(f, cues.has_other());
    let runs = if HAS_MASK.find(text, 0, text.len()).is_some() { mask::runs(text) } else { vec![] };
    if runs.is_empty() && phrases.is_empty() {
        return vec![];
    }
    let ctx = Context::new(text, cues, &phrases);
    let mut out: Vec<Match> = runs.iter().filter_map(|r| run_match(f, &ctx, r)).collect();
    tails::find(text, f, &ctx, &phrases, &mut out);
    out
}

/// A mask run as a partial value, typed by its layout or by its context.
fn run_match(folded: &Text, ctx: &Context<'_>, masked: &Run) -> Option<Match> {
    let (a, b) = (masked.start, masked.end);
    let run = masked.masked.as_str();
    let shape = if run.chars().count() > 5 { shape(run) } else { None };
    // '***** 5/5', '**** 3 Sterne', '•••••••• (8 Zeichen)': a rating or a password field
    if shape.is_none()
        && (few_digits(run, 3) && rating_or_password(folded, a, b) || few_digits(run, 2) && loose_tail(run))
    {
        return None;
    }
    let cue = ctx.before(a, CONTEXT_BEFORE, true, &[]).or_else(|| ctx.after(b, AFTER));
    let kind: String = match (cue, shape) {
        (None, None) => return None,
        (Some(cue), None) => {
            let kind = context_kind(&cue.kind, run);
            if kind == "CARD" && !payment_card(folded, cue) {
                return None;
            }
            kind
        }
        (Some(cue), Some(_)) if !GENERIC.contains(&&*cue.kind) => cue.kind.to_string(),
        (_, Some(span_start)) => span_start.to_owned(),
    };
    Some(Match::new(a, b, format!("{kind}_PARTIAL"), run, Reason::Pattern))
}

/// The kind a context item gives a run: its own kind, or for a generic one (a last-N phrase, a field name, a
/// "masked" word) the run's layout, else a card for a short tail after a phrase and an ID otherwise.
fn context_kind(kind: &str, run: &str) -> String {
    if !GENERIC.contains(&kind) {
        return kind.to_owned();
    }
    let short = run.chars().filter(|&c| is_digit(c)).count() <= 4;
    shape(run).unwrap_or(if kind != "MASKED" && short { "CARD" } else { "ID" }).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(s: &str) -> Vec<(usize, usize, String, String)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        partials(&t, &cues).into_iter().map(|m| (m.start, m.end, m.kind, m.value)).collect()
    }

    fn kinds(s: &str) -> Vec<String> {
        find(s).into_iter().map(|m| m.2).collect()
    }

    #[test]
    fn a_layout_names_the_value_on_its_own() {
        assert_eq!(find("**** **** **** 4417"), [(0, 19, "CARD_PARTIAL".into(), "**** **** **** 4417".into())]);
        assert_eq!(kinds("ref ***-**-4417"), ["ID_PARTIAL"]);
        assert_eq!(kinds("ring +44 **** 4417"), ["PHONE_PARTIAL"]);
    }

    #[test]
    fn the_value_keeps_the_mask_as_stars() {
        assert_eq!(find("visa •••• 4417"), [(5, 14, "CARD_PARTIAL".into(), "**** 4417".into())]);
    }

    #[test]
    fn a_run_without_a_layout_needs_context() {
        assert_eq!(kinds("visa ****4417"), ["CARD_PARTIAL"]);
        assert_eq!(kinds("account ****4417"), ["ACCOUNT_PARTIAL"]);
        assert_eq!(kinds("****4417 on my visa"), ["CARD_PARTIAL"], "context just after");
        assert!(find("code ****4417").is_empty());
    }

    #[test]
    fn a_generic_context_takes_the_kind_from_the_digits() {
        assert_eq!(kinds("ending in ****4417"), ["CARD_PARTIAL"], "a short tail after a phrase");
        assert_eq!(kinds("ending in ****441723"), ["ID_PARTIAL"], "a longer one");
        assert_eq!(kinds("partially shown ****4417"), ["ID_PARTIAL"], "after a masked word");
    }

    #[test]
    fn ratings_and_passwords_are_not_masks() {
        assert!(find("rating ***** 5/5").is_empty());
        assert!(find("password ******** (8 chars)").is_empty());
    }

    #[test]
    fn a_card_word_of_a_non_payment_card_is_vetoed() {
        assert!(find("gift card ****4417").is_empty());
    }

    #[test]
    fn a_last_n_phrase_types_its_tail() {
        assert_eq!(find("my visa ending in 4417"), [(18, 22, "CARD_PARTIAL".into(), "4417".into())]);
        assert_eq!(kinds("my account ends in 4417"), ["ACCOUNT_PARTIAL"]);
        assert_eq!(kinds("the last four of my card are 4417"), ["CARD_PARTIAL"], "a kind noun after the phrase");
    }

    #[test]
    fn last_n_vetoes() {
        assert!(find("my visa ending in 2031").is_empty(), "a year");
        assert!(find("my visa ending in 4417 euro").is_empty(), "an amount");
        assert!(find("my visa ending in 441").is_empty(), "a card tail has four digits");
        assert!(find("the series ending in 4417").is_empty(), "nothing types it");
    }

    #[test]
    fn a_field_name_holds_a_partial_value() {
        assert_eq!(kinds("card_tail: 4417"), ["CARD_PARTIAL"]);
        assert_eq!(kinds("ssn_tail: 4417"), ["US_SSN_PARTIAL"], "the kind of the cue in the key");
        assert_eq!(kinds("payment_tail=4417"), ["CARD_PARTIAL"], "a payment word in the key");
        assert!(find("page_tail: 4417").is_empty(), "no kind noun");
        assert!(find("card_tail 4417").is_empty(), "a field name needs a colon or an equals sign");
        assert_eq!(kinds("card_last4 4417"), ["CARD_PARTIAL"], "a last-N phrase needs none");
    }
}
