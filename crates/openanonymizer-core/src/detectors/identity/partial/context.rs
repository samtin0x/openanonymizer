//! What a partly disclosed value is: the cues of the text, the card, account and "masked" words and the last-N
//! phrases around it, and whether a card word names a payment card.

use crate::cues::{Cue, Cues, Dispatch, NEG};
use crate::detectors::identity::binding::crosses_field;
use crate::detectors::identity::LazyRx;
use crate::rule;
use crate::rules;
use crate::text::Text;
use std::sync::{Arc, LazyLock};

static SENT_END: LazyRx = rule!("partial.sent_end");
static CLAUSE_END: LazyRx = rule!("partial.clause_end");
static PAY: LazyRx = rule!("partial.pay");
static NOT_PAY: LazyRx = rule!("partial.not_pay");
static PW_RATE: LazyRx = rule!("partial.pw_rate");
static GENERIC_CARD: LazyRx = rule!("partial.generic_card");

/// The context words: card schemes and card words (`CARD`), account words (`ACCOUNT`) and "masked" words
/// (`MASKED`).
pub(super) static CONTEXT: LazyLock<Scan> = LazyLock::new(|| Scan::from_rules("context"));
/// The last-N phrases (`LAST`: "ending in", "末尾") and the partial-value field names (`KEY`: "`card_last4`").
pub(super) static PHRASES: LazyLock<Scan> = LazyLock::new(|| Scan::from_rules("phrases"));

/// A word list matched three ways, each through a first-character dispatch: whole words of the Latin and Cyrillic
/// scripts, word endings of compounds ("betalingskort"), and words of the scripts written without spaces.
pub(super) struct Scan {
    word: Dispatch,
    infix: Dispatch,
    other: Dispatch,
}

impl Scan {
    fn from_rules(name: &str) -> Scan {
        let table = &rules::file("partial").table[name];
        let part = |script: &str| Dispatch::from_table(&format!("partial.{name}.{script}"), &table[script]);
        Scan { word: part("word"), infix: part("infix"), other: part("other") }
    }

    /// Every match in the folded text `f`, as cues named by their list; `has_other` says whether `f` has
    /// characters of the scripts without spaces.
    pub(super) fn find(&self, f: &Text, has_other: bool) -> Vec<Cue> {
        let mut ms = self.word.find_all(f);
        ms.extend(self.infix.find_all(f));
        if has_other {
            ms.extend(self.other.find_all(f));
        }
        ms.iter().map(|m| Cue::new(m.start, m.end, Arc::from(m.last_named_group().unwrap_or_default()))).collect()
    }
}

/// The cues, context words and phrases of a text, in order of their end.
pub(super) struct Context<'t> {
    text: &'t Text,
    items: Vec<Cue>,
    ends: Vec<usize>,
}

impl<'t> Context<'t> {
    pub(super) fn new(text: &'t Text, cues: &Cues, phrases: &[Cue]) -> Context<'t> {
        let mut items: Vec<Cue> = cues.items.iter().filter(|c| !c.is("UK_POSTCODE")).cloned().collect();
        items.extend(CONTEXT.find(&cues.folded, cues.has_other()));
        items.extend(phrases.iter().cloned());
        items.sort_by_key(|c| c.end);
        let ends = items.iter().map(|c| c.end).collect();
        Context { text, items, ends }
    }

    /// Every item, in order of its end.
    pub(super) fn items(&self) -> &[Cue] {
        &self.items
    }

    /// The nearest item ending at or before `pos`, at most `window` characters away and of a kind not in `skip`,
    /// unless a negative cue (order, invoice...) is nearer. With `field`, the item must stand in the same field
    /// as `pos`.
    pub(super) fn before(&self, pos: usize, window: usize, field: bool, skip: &[&str]) -> Option<&Cue> {
        let n = self.ends.partition_point(|&p| p <= pos);
        for c in self.items[..n].iter().rev() {
            if pos - c.end > window {
                break;
            }
            if c.is(NEG) {
                return None;
            }
            if !skip.contains(&&*c.kind) && c.start < pos && !(field && crosses_field(self.text, c.end, pos)) {
                return Some(c);
            }
        }
        None
    }

    /// The first item (in order of its end) starting at most `window` characters after `pos`, in the same
    /// sentence and field, other than a negative cue.
    pub(super) fn after(&self, pos: usize, window: usize) -> Option<&Cue> {
        self.items.iter().find(|c| {
            (pos..=pos + window).contains(&c.start)
                && !c.is(NEG)
                && SENT_END.find(self.text, pos, c.start).is_none()
                && !crosses_field(self.text, pos, c.start)
        })
    }
}

/// The window `s - before .. e + after` of the folded text `f`, cut at sentence, line and table-cell ends.
pub(super) fn sentence(f: &Text, s: usize, e: usize, before: usize, after: usize) -> (usize, usize) {
    let mut lo = s.saturating_sub(before);
    let hi = (e + after).min(f.len());
    if let Some(m) = CLAUSE_END.find_all(f, lo, s).last() {
        lo = m.end;
    }
    let hi = CLAUSE_END.find(f, e, hi).map_or(hi, |m| m.start);
    (lo, hi)
}

/// Whether the card word `c` names a payment card. A scheme or a credit, debit, bank or card-number word in the
/// same sentence says yes; a deck, game, memory, loyalty or boarding word next to it (or at the start of the
/// compound: "bordkort") says no; a bare card word is taken as a payment card. A cue that is not a generic card
/// word (an ID, phone or account cue, a "masked" word) passes.
pub(super) fn payment_card(f: &Text, c: &Cue) -> bool {
    let (lo, hi) = sentence(f, c.start, c.end, 60, 40);
    if PAY.find(f, lo, hi).is_some() {
        return true;
    }
    let word = Text::new(f.sub(c.start, c.end));
    if GENERIC_CARD.find_exact(&word, 0, word.len()).is_none() {
        return true;
    }
    let (lo, hi) = sentence(f, c.start, c.end, 25, 25);
    NOT_PAY.find(f, lo, hi).is_none() && NOT_PAY.find_anchored(&word, 0, word.len()).is_none()
}

/// A password or rating word in the sentence around `a..b`: the stars there are a password field or a rating.
pub(super) fn rating_or_password(f: &Text, a: usize, b: usize) -> bool {
    let (lo, hi) = sentence(f, a, b, 40, 25);
    PW_RATE.find(f, lo, hi).is_some()
}

/// Whether a payment-card word stands in `f[a..b]`.
pub(super) fn payment_word_in(f: &Text, a: usize, b: usize) -> bool {
    PAY.find(f, a, b).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cues(s: &str) -> (Text, Cues) {
        let t = Text::new(s);
        let c = Cues::new(&t, (2026, 1, 15), false);
        (t, c)
    }

    fn kinds(s: &str, scan: &Scan) -> Vec<(usize, usize, String)> {
        let (_, c) = cues(s);
        scan.find(&c.folded, c.has_other()).into_iter().map(|c| (c.start, c.end, c.kind.to_string())).collect()
    }

    #[test]
    fn context_words_are_found_by_list() {
        assert_eq!(kinds("my visa card", &CONTEXT), [(3, 7, "CARD".into()), (8, 12, "CARD".into())]);
        assert_eq!(kinds("konto i banken", &CONTEXT), [(0, 5, "ACCOUNT".into())]);
        assert_eq!(kinds("a masked value", &CONTEXT), [(2, 8, "MASKED".into())]);
        assert_eq!(kinds("betalingskort", &CONTEXT), [(9, 13, "CARD".into())], "a compound ending");
        assert_eq!(kinds("信用卡", &CONTEXT), [(2, 3, "CARD".into())], "a script without spaces");
        assert!(kinds("cardboard", &CONTEXT).is_empty(), "a whole word only");
    }

    #[test]
    fn phrases_are_last_n_wording_or_field_names() {
        assert_eq!(kinds("ending in 4417", &PHRASES), [(0, 9, "LAST".into())]);
        assert_eq!(kinds("endet auf 4417", &PHRASES), [(0, 9, "LAST".into())]);
        assert_eq!(kinds("card_last4: 4417", &PHRASES), [(5, 10, "LAST".into())]);
        assert_eq!(kinds("card_tail: 4417", &PHRASES), [(5, 9, "KEY".into())]);
        assert_eq!(kinds("尾号 4417", &PHRASES), [(0, 2, "LAST".into())]);
    }

    #[test]
    fn before_stops_at_a_negative_cue_and_at_a_field_end() {
        let (t, c) = cues("visa card, order number ****");
        let ctx = Context::new(&t, &c, &[]);
        assert!(ctx.before(24, 60, true, &[]).is_none(), "the order cue is nearer");
        let (t, c) = cues("visa card ****");
        let ctx = Context::new(&t, &c, &[]);
        assert_eq!(ctx.before(10, 60, true, &[]).map(|c| c.start), Some(5));
        assert_eq!(ctx.before(10, 60, true, &["CARD"]), None, "skipped kinds");
        let (t, c) = cues("visa\nPhone: 1 ****");
        let ctx = Context::new(&t, &c, &[]);
        assert!(ctx.before(14, 60, true, &[]).is_none_or(|c| !c.is("CARD")), "another field in between");
        assert!(ctx.before(14, 60, false, &[]).is_some());
    }

    #[test]
    fn after_stays_in_the_sentence() {
        let (t, c) = cues("**** 4417 visa");
        let ctx = Context::new(&t, &c, &[]);
        assert_eq!(ctx.after(9, 25).map(|c| c.start), Some(10));
        let (t, c) = cues("**** 4417. Visa");
        let ctx = Context::new(&t, &c, &[]);
        assert!(ctx.after(9, 25).is_none(), "a sentence end in between");
    }

    #[test]
    fn sentence_cuts_the_window_at_clause_ends() {
        let f = Text::new("first part. the card | next cell");
        assert_eq!(sentence(&f, 16, 20, 60, 40), (12, 21));
    }

    #[test]
    fn a_card_word_is_a_payment_card_unless_a_non_payment_word_is_near() {
        let card = |s: &str, at: usize, len: usize| {
            let f = Text::new(s);
            payment_card(&f, &Cue::new(at, at + len, Arc::from("CARD")))
        };
        assert!(card("my card ending", 3, 4), "a bare card word");
        assert!(card("credit card ending", 7, 4), "a credit word");
        assert!(!card("the gift card ending", 9, 4), "a gift card");
        assert!(!card("bordkortet ending", 0, 10), "a boarding-card compound");
        assert!(card("bordkortet visa ending", 0, 10), "a scheme in the sentence");
        assert!(card("account ending", 0, 7), "not a generic card word");
    }

    #[test]
    fn rating_and_password_words() {
        let f = Text::new("password: ******** (8)");
        assert!(rating_or_password(&f, 10, 18));
        let f = Text::new("rated ***** 5/5");
        assert!(rating_or_password(&f, 6, 11));
        let f = Text::new("card **** 4417");
        assert!(!rating_or_password(&f, 5, 14));
    }
}
