//! International numbers: '+' or '00', a calling code and the national number.
//!
//! A number the plan of its calling code accepts is a phone on its own ([`intl_phones`], part of the typed
//! finders): valid, or possible when written with '+' ("+44 7700 900842" sits in a range set aside for drama:
//! possible, never valid). Outside the plan ([`named_intl_phones`]), a phone word or a verb of calling right before
//! the number ("call us at +44 20 7946 095", a digit short), or a postposed phone word right after it, still makes it
//! one to call: PHONE when its length is possible, else `PHONE_UNVERIFIED`. A weak noun ("number", "contact") only
//! supports a possible length. Without such a word, a number outside the plan is left alone.

use super::context::{near, number_of, PhoneCtx};
use super::{ext_end, plan, AMOUNT, COMPOUND, CURRENCY, TIME_AFTER, UNIT_AFTER};
use crate::cues::{hint_after, NEG};
use crate::detectors::identity::quantity::{named_after, quantity_after, timestamp};
use crate::detectors::identity::LazyRx;
use crate::detectors::{Match, Reason, SpanIndex};
use crate::matching::RxMatch;
use crate::rule;
use crate::text::fold::fold;
use crate::text::Text;

pub(super) static PHONE_INTL: LazyRx = rule!("phone.rx_phone_intl");
static INTL_GROUPS: LazyRx = rule!("phone.intl_groups");

/// How many characters after a number are read for a unit or currency.
const QUANTITY_LOOKAHEAD: usize = 24;

/// Only texts with a '+' or a "00" can hold an international number.
pub(super) fn may_hold_intl(text: &Text) -> bool {
    let s = text.as_str();
    s.contains('+') || s.contains("00")
}

/// The number written with '+' for the parser: "00" becomes '+'.
fn with_plus(raw: &str) -> String {
    match raw.strip_prefix("00") {
        Some(rest) => format!("+{rest}"),
        None => raw.to_string(),
    }
}

/// An international candidate the plan of its calling code accepts.
fn intl_phone(m: &RxMatch, text: &Text) -> Option<Match> {
    let raw = m.as_str(text);
    let n = plan::parse(&with_plus(raw), None).ok()?;
    // an amount with a sign: "+31 700 000 000 kr", "+48 000 000 000 zł"
    let after = Text::new(&fold(text.sub(m.end, m.end + QUANTITY_LOOKAHEAD)));
    if quantity_after(&after, 0) || AMOUNT.is_full_match(raw) {
        return None;
    }
    if plan::is_valid(&n) || raw.starts_with('+') && plan::is_possible(&n) {
        let value = format!("+{}{}", n.country_code, n.national_number);
        return Some(Match::new(m.start, ext_end(text, m.end), "PHONE", value, Reason::Pattern));
    }
    None
}

/// The international numbers in `text` that the plan of their calling code accepts, scanned like the typed
/// finders: after a match the scan goes on at its end, after a rejected candidate one character on.
pub(crate) fn intl_phones(text: &Text) -> Vec<Match> {
    let mut out = vec![];
    if !may_hold_intl(text) {
        return out;
    }
    let mut pos = 0;
    while let Some(m) = PHONE_INTL.find(text, pos, text.len()) {
        match intl_phone(&m, text) {
            Some(r) => {
                pos = r.end;
                out.push(r);
            }
            None => pos = m.start + 1,
        }
    }
    out
}

/// A quantity, an amount or a time around the candidate at `a..b`, not a number to call.
fn quantity_or_time(ctx: &PhoneCtx<'_>, raw: &str, a: usize, b: usize) -> bool {
    let text = ctx.text;
    quantity_after(&ctx.cues.folded, b)
        || AMOUNT.is_full_match(raw)
        || CURRENCY.find(text, a.saturating_sub(4), a).is_some()
        || UNIT_AFTER.find_anchored(text, b, text.len()).is_some()
        || timestamp(text, a, b)
        || TIME_AFTER.find_anchored(text, b, text.len()).is_some()
        || named_after(text, ctx.cues, b)
}

/// No calling code starts with 0 (ITU-T E.164): "000...", "+0 123 ...".
fn zero_country_code(raw: &str) -> bool {
    match raw.strip_prefix("00") {
        Some(rest) => rest.starts_with('0'),
        None => raw.strip_prefix('+').is_some_and(|r| r.trim_start_matches([' ', '(']).starts_with('0')),
    }
}

/// The international numbers that a phone word, a verb of calling or a postposed phone word names, outside the
/// plan. `found` holds the national phones of the same text.
pub(super) fn named_intl_phones(ctx: &PhoneCtx<'_>, found: &[Match]) -> Vec<Match> {
    let (text, cues) = (ctx.text, ctx.cues);
    let f = &cues.folded;
    let mut out = vec![];
    let earlier = SpanIndex::new(ctx.taken.iter().chain(found).map(|t| (t.start, t.end)));
    for hit in PHONE_INTL.find_all(text, 0, text.len()) {
        let (a, b) = (hit.start, hit.end);
        if earlier.overlaps(a, b) {
            continue;
        }
        let raw = hit.as_str(text);
        let rt = Text::new(raw);
        let groups: Vec<&str> = INTL_GROUPS.find_all(&rt, 0, rt.len()).iter().map(|group| group.as_str(&rt)).collect();
        let idd = raw.starts_with("00");
        let digits: usize = groups.iter().map(|group| group.chars().count()).sum::<usize>() - if idd { 2 } else { 0 };
        // one unbroken run, or a run ending in one digit, is a code rather than a written number
        if !(8..=15).contains(&digits)
            || !(2..=6).contains(&groups.len())
            || groups[groups.len() - 1].chars().count() == 1
        {
            continue;
        }
        if quantity_or_time(ctx, raw, a, b) {
            continue;
        }
        let cue = ctx.cue(a);
        let (head, n) = (ctx.hint(a), ctx.neg(a));
        // "serial +0044 1234 5678", "order no. +41 ...", '"account_numbers": ["0042-117-009316"'
        let neg_named =
            n.is_some_and(|n| head.is_none_or(|head| n >= head || COMPOUND.find_exact(f, n, head).is_some()));
        if cue.as_ref().is_some_and(|c| c.is(NEG)) || neg_named || zero_country_code(raw) {
            continue;
        }
        let weak_noun = head.is_some_and(|head| near(text, head, a) && !number_of(f, head, a));
        let named = cue.as_ref().is_some_and(|c| c.is("PHONE"))
            || weak_noun && head.is_some_and(|head| cues.hint_is_verb(head))
            || !hint_after(f, b).is_empty();
        if !named && !weak_noun {
            continue;
        }
        let possible = plan::parse(&with_plus(raw), None).is_ok_and(|n| plan::is_possible(&n));
        if !named && !possible {
            continue; // "Line number +123 456 78 90", "Contact sheet rev +12-34 567-890"
        }
        let kind = if possible { "PHONE" } else { "PHONE_UNVERIFIED" };
        let all: String = groups.concat();
        let value = format!("+{}", all.chars().skip(if idd { 2 } else { 0 }).collect::<String>());
        out.push(Match::new(a, ext_end(text, b), kind, value, Reason::Shape));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cues::Cues;

    fn intl(s: &str) -> Vec<(usize, usize, String, String)> {
        intl_phones(&Text::new(s)).into_iter().map(|m| (m.start, m.end, m.kind, m.value)).collect()
    }

    fn named(s: &str) -> Vec<(String, String, Reason)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        named_intl_phones(&PhoneCtx::new(&t, &cues, &[]), &[])
            .into_iter()
            .map(|m| (m.kind, m.value, m.reason))
            .collect()
    }

    #[test]
    fn plan_valid_international_numbers() {
        assert_eq!(intl("call +44 20 7946 0958 now"), [(5, 21, "PHONE".into(), "+442079460958".into())]);
        assert_eq!(intl("0049 30 1234567"), [(0, 15, "PHONE".into(), "+49301234567".into())]);
        // the leading zero of an Italian number is not part of the value
        assert_eq!(intl("+39 06 1234 5678")[0].3, "+39612345678");
        // possible with '+', so a phone; with "00" it must be valid
        assert_eq!(intl("+44 7700 900842").len(), 1);
        assert!(intl("0044 7700 900842").is_empty());
    }

    #[test]
    fn extensions_join_the_number() {
        assert_eq!(intl("+44 20 7946 0958 ext. 3421")[0].1, 26);
    }

    #[test]
    fn signed_amounts_are_not_phones() {
        assert!(intl("+31 700 000 000 kr").is_empty());
        assert!(intl("+48 000 000 000").is_empty());
        assert!(intl("no plus or zeros 2079460958").is_empty());
    }

    #[test]
    fn named_numbers_outside_the_plan() {
        // a digit short of the plan's length, after a verb of calling
        assert_eq!(named("call us at +44 20 7946 095"), [("PHONE".into(), "+44207946095".into(), Reason::Shape)]);
        // no plan has calling code 99: not even a possible length
        assert_eq!(
            named("Telefon: +99 123 456 789 012 345"),
            [("PHONE_UNVERIFIED".into(), "+99123456789012".into(), Reason::Shape)]
        );
    }

    #[test]
    fn unnamed_numbers_and_vetoes() {
        assert!(named("ref +44 20 7946 095").is_empty());
        assert!(named("order no. +41 44 668 18 00").is_empty());
        assert!(named("call +0 123 456 789").is_empty());
        assert!(named("call +4420794609").is_empty(), "one unbroken run");
        assert!(named("call +44 20 7946 09 5").is_empty(), "a last group of one digit");
    }
}
