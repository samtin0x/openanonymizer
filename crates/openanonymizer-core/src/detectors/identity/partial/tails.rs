//! The visible tail after a last-N phrase ("ending in 4417", "末尾 4417") or a partial-value field name
//! ("`card_last4`: 4417").

use super::context::{payment_card, payment_word_in, Context};
use super::{AFTER, GENERIC, LAST_BEFORE, LAST_FAR};
use crate::cues::{Cue, NEG};
use crate::detectors::identity::quantity::quantity_after;
use crate::detectors::identity::LazyRx;
use crate::detectors::{Match, Reason};
use crate::rule;
use crate::text::Text;
use std::collections::HashMap;
use std::sync::Arc;

static TAIL: LazyRx = rule!("partial.tail");
static OF_NOUN: LazyRx = rule!("partial.of_noun");
static NUM_WORD: LazyRx = rule!("partial.num_word");
static UNIT: LazyRx = rule!("partial.unit");
static YEAR: LazyRx = rule!("partial.year");
static EXPLICIT: LazyRx = rule!("partial.explicit");
static KEY_FORM: LazyRx = rule!("partial.key_form");
static KEY_HEAD: LazyRx = rule!("partial.key_head");
static SENT_END: LazyRx = rule!("partial.sent_end");

/// The kinds a 19xx / 20xx tail cannot have without "last four digits" wording: "ending in 2031" is a year far
/// more often than a card or account tail.
const YEAR_SHY: [&str; 3] = ["CARD", "ACCOUNT", "IBAN"];

/// A phrase and the tail it introduces.
struct Tail<'c> {
    phrase: &'c Cue,
    /// The digits.
    start: usize,
    end: usize,
    /// The kind noun between the phrase and the digits ("the last four of my SSN are ...").
    noun: Option<&'c Cue>,
}

/// The tails of `phrases` that a kind noun, a context word or a field name types, appended to `out` (which
/// holds the mask runs already found: a tail overlapping one is skipped).
pub(super) fn find(text: &Text, f: &Text, ctx: &Context<'_>, phrases: &[Cue], out: &mut Vec<Match>) {
    let mut taken: Vec<(usize, usize)> = out.iter().map(|m| (m.start, m.end)).collect();
    let mut nouns: HashMap<usize, &Cue> = HashMap::new();
    for c in ctx.items() {
        if !GENERIC.contains(&&*c.kind) && !c.is(NEG) {
            nouns.insert(c.start, c);
        }
    }
    for phrase in phrases {
        let Some(tail) = tail_of(f, phrase, &nouns) else { continue };
        let (a, b) = (tail.start, tail.end);
        if taken.iter().any(|&(x, y)| x < b && a < y)
            || UNIT.find_anchored(f, b, f.len()).is_some()
            || quantity_after(f, b)
        {
            continue;
        }
        let Some(kind) = kind_of(text, f, ctx, &tail) else { continue };
        out.push(Match::new(a, b, format!("{kind}_PARTIAL"), text.sub(a, b), Reason::Pattern));
        taken.push((a, b));
    }
}

/// The digits after `phrase`, directly or after a kind noun ("the last four of my card are 4417").
fn tail_of<'c>(f: &Text, phrase: &'c Cue, nouns: &HashMap<usize, &'c Cue>) -> Option<Tail<'c>> {
    let (ps, pe) = (phrase.start, phrase.end);
    let mut noun = None;
    let mut m = TAIL.find_anchored(f, pe, f.len());
    if m.is_none() && phrase.is("LAST") {
        noun = OF_NOUN.find_anchored(f, pe, f.len()).and_then(|g| nouns.get(&g.end).copied());
        if let Some(n) = noun {
            let from = NUM_WORD.find_anchored(f, n.end, f.len()).map_or(n.end, |w| w.end);
            m = TAIL.find_anchored(f, from, f.len());
        }
    }
    let m = m?;
    // 以下4桁: "the following four digits"
    if f.ch(ps) == '下' && ps > 0 && f.ch(ps - 1) == '以' {
        return None;
    }
    let (start, end) = m.group(1)?;
    Some(Tail { phrase, start, end, noun })
}

/// The kind of a tail, or None when nothing types it as a card, ID, account or phone tail.
fn kind_of(text: &Text, folded: &Text, ctx: &Context<'_>, tail: &Tail<'_>) -> Option<Arc<str>> {
    let (a, b) = (tail.start, tail.end);
    let (ps, pe) = (tail.phrase.start, tail.phrase.end);
    let last = tail.phrase.is("LAST");
    let year = b - a == 4 && YEAR.find_exact(folded, a, b).is_some() && last && EXPLICIT.find(folded, ps, pe).is_none();
    let key = KEY_FORM.find_anchored(folded, pe, folded.len()).is_some();
    if tail.phrase.is("KEY") && !key {
        return None;
    }
    let card_tail = |c: &Cue| (4..=5).contains(&(b - a)) && payment_card(folded, c);
    if let Some(noun) = tail.noun {
        let kind = &noun.kind;
        if &**kind == "CARD" && !card_tail(noun) || year && YEAR_SHY.contains(&&**kind) {
            return None;
        }
        return Some(kind.clone());
    }
    if key {
        return key_kind(folded, ctx, ps);
    }
    let mut c = ctx.before(ps, LAST_BEFORE, false, &["LAST", "KEY"]);
    if c.is_some_and(|c| SENT_END.find(text, c.end, ps).is_some()) {
        c = None;
    }
    let mut c = c.or_else(|| ctx.after(b, AFTER));
    if c.is_none() && b - a == 4 && a - pe <= 2 {
        // "Terminan en 3864" answering a question about the card a turn earlier
        c = ctx.before(ps, LAST_FAR, false, &GENERIC);
    }
    let c = c.filter(|c| !c.is("LAST") && !c.is("KEY"))?;
    let kind: Arc<str> = if c.is("MASKED") { Arc::from("CARD") } else { c.kind.clone() };
    match &*kind {
        // a card tail is four (Amex: five) digits after a payment card ("Kortspillet ... 52 kort")
        "CARD" if !card_tail(c) => None,
        // "O contrato com final 24 meses"
        "ACCOUNT" | "IBAN" if b - a < 3 => None,
        // "the card game series is ending in 2029" (an ID can end in a birth year)
        k if year && YEAR_SHY.contains(&k) => None,
        _ => Some(kind),
    }
}

/// The kind a partial-value field name refers to: a kind noun in the key ("`card_last4`", "`ssn_last4`") or earlier
/// in the same record ('"card": {"brand": "visa", "last4": ...}'). A key with none ("`page_last4`", "`row_last4`")
/// is not a card or ID tail, unless the key itself has a payment word ("`payment_last4`").
fn key_kind(f: &Text, ctx: &Context<'_>, ps: usize) -> Option<Arc<str>> {
    const SKIP: [&str; 3] = ["LAST", "KEY", "MASKED"];
    match ctx.before(ps, LAST_BEFORE, true, &SKIP).or_else(|| ctx.before(ps, LAST_BEFORE, false, &SKIP)) {
        Some(c) if c.is("CARD") && !payment_card(f, c) => None,
        Some(c) => Some(c.kind.clone()),
        None => {
            let h = KEY_HEAD.find(f, ps.saturating_sub(30), ps)?;
            payment_word_in(f, h.start, ps).then(|| Arc::from("CARD"))
        }
    }
}
