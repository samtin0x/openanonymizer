//! National-format phone numbers (no '+'): digit groups joined by one separator, or a parenthesised area code.
//!
//! A layout alone makes a phone only when it is national phone notation (a trunk prefix, NANP, a parenthesised
//! area code, the Russian trunk 8, the Nordic, Spanish and Brazilian groupings, a bare Chinese mobile) and the number
//! is valid in one of the plans the engine knows. Any other layout, or unseparated digits, need a phone word or a
//! weak hint ("number", "call", "SMS", "联系") just before, or a postposed phone word just after. A nearer
//! identifier cue, a nearby object word (order, invoice...), a date, an amount or a checksum match wins over the
//! phone.

use super::context::{near, number_of, PhoneCtx};
use super::intl::{may_hold_intl, named_intl_phones};
use super::regions::{mobile_in, valid_in, valid_or_possible, written_in};
use super::shape::{date8, date_head, id_shape, layout, num_range, Layout};
use super::{ext_end, COMPOUND, CURRENCY, TIME_AFTER, UNIT_AFTER};
use crate::cues::{hint_after, Cue, Cues, HintLabel, NEG};
use crate::detectors::identity::acronym::tight_gap;
use crate::detectors::identity::contextual::shape::hours_range;
use crate::detectors::identity::quantity::{named_after, quantity_after, round_count, timestamp};
use crate::detectors::identity::{LazyRx, LazySet, CLAUSE_OPEN, DATE};
use crate::detectors::{Detector, Match, Reason};
use crate::text::chars::{is_alphabetic, is_decimal, is_digit, is_space};
use crate::text::Text;
use crate::{rule, rules};
use std::sync::LazyLock;

static NAT: LazyRx = rule!("phone.rx_nat");
static GROUPS: LazyRx = rule!("phone.groups");
static DATE_HEAD: LazyRx = rule!("phone.date_head");
static THOUSANDS: LazyRx = rule!("phone.thousands");
static MONTH_YEAR: LazyRx = rule!("phone.month_year");
static BARE_PHONE: LazyRx = rule!("phone.bare_phone");
static TRUNK_AREA: LazyRx = rule!("phone.trunk_area");
static IP4: LazyRx = rule!("phone.ip4");
static HOURS: LazyRx = rule!("phone.hours");
static SLASH_YEAR: LazyRx = rule!("phone.slash_year");
static DM_RANGE: LazyRx = rule!("phone.dm_range");
static DMY_SPACED: LazyRx = rule!("contextual.dmy_spaced");
static LOTTERY: LazyRx = rule!("phone.lottery");
static CALL_GAP: LazyRx = rule!("phone.call_gap");
static OWN_GAP: LazyRx = rule!("phone.own_gap");
static MIT: LazyRx = rule!("phone.mit");
static SPEAKERS: LazySet = LazyLock::new(|| rules::set("phone.speakers"));

/// Candidates need at least this many characters and digits.
const MIN_DIGITS: usize = 8;
/// A phone number has 8 to 12 digits.
const DIGITS: std::ops::RangeInclusive<usize> = 8..=12;
/// Drawn lottery numbers are named within this many characters before them.
const LOTTERY_WINDOW: usize = 60;

/// The candidate `a..b`, its text and its digit groups.
struct Candidate<'t> {
    a: usize,
    b: usize,
    raw: &'t str,
    groups: Vec<&'t str>,
}

impl<'t> Candidate<'t> {
    fn new(text: &'t Text, a: usize, b: usize) -> Candidate<'t> {
        let raw = text.sub(a, b);
        let rt = Text::new(raw);
        let groups = GROUPS
            .find_all(&rt, 0, rt.len())
            .iter()
            .map(|g| {
                let (x, y) = (rt.byte(g.start), rt.byte(g.end));
                &raw[x..y]
            })
            .collect();
        Candidate { a, b, raw, groups }
    }

    fn digits(&self) -> usize {
        self.groups.iter().map(|g| g.chars().count()).sum()
    }

    fn first(&self) -> char {
        self.raw.chars().next().unwrap_or(' ')
    }
}

/// Not a phone: a date, a time, an IP address, opening hours, a file number with a year, an amount, a count, a
/// date or number range, drawn lottery numbers, or a value an object word right after it names.
fn dated_or_counted(ctx: &PhoneCtx<'_>, c: &Candidate<'_>) -> bool {
    let (text, raw, a, b) = (ctx.text, c.raw, c.a, c.b);
    let trunk = TRUNK_AREA.is_match_at_start(raw) && ctx.phone_led(a);
    let dated = !trunk && (DATE.is_full_match(raw) || timestamp(text, a, b) || date_head(raw));
    if dated
        || MONTH_YEAR.is_match_str(raw)
        || TIME_AFTER.find_anchored(text, b, text.len()).is_some()
        || a > 1 && "/.:".contains(text.ch(a - 1)) && is_digit(text.ch(a - 2))
        || IP4.is_full_match(raw)
        || HOURS.is_full_match(raw)
        || SLASH_YEAR.is_match_str(raw)
    {
        return true;
    }
    // (three capitals that are a phone word, "GSM 0470 ...", "TEL 0612 ...", are no currency code)
    let currency =
        CURRENCY.find(text, a.saturating_sub(4), a).is_some() && !ctx.cues.before(a, 2).is_some_and(|c| c.is("PHONE"));
    if currency || UNIT_AFTER.find_anchored(text, b, text.len()).is_some() || quantity_after(&ctx.cues.folded, b) {
        return true;
    }
    if DMY_SPACED.is_full_match(raw)
        || hours_range(raw)
        || named_after(text, ctx.cues, b)
        || num_range(raw)
        || DM_RANGE.is_full_match(raw)
    {
        return true;
    }
    c.groups.len() >= 4
        && c.groups.iter().all(|g| g.chars().count() == 2)
        && LOTTERY.find(&ctx.cues.folded, a.saturating_sub(LOTTERY_WINDOW), a).is_some()
}

/// The layout the candidate stands on, if any: unseparated digits never do (except a Chinese mobile), nor do
/// thousands groups without a trunk prefix (except the Spanish and NANP layouts).
fn standing_layout(c: &Candidate<'_>) -> Option<Layout> {
    if c.groups.len() <= 1 && c.first() == '(' {
        return None;
    }
    let l = layout(c.raw, &c.groups)?;
    if l != Layout::Cn && c.groups.len() == 1 {
        return None;
    }
    if THOUSANDS.is_full_match(c.raw) && c.first() != '0' && !matches!(l, Layout::Es9 | Layout::Nanp) {
        return None;
    }
    Some(l)
}

/// A negative cue labels the number directly ("order 0612345678", "Bestellnr.: 0151 2345 678"), unless it is a chat
/// speaker's label ("Kunde: 0612...").
fn neg_labels(ctx: &PhoneCtx<'_>, cue: &Cue, a: usize) -> bool {
    let f = &ctx.cues.folded;
    let no_words = !ctx.text.slice(cue.end, a).iter().any(|&c| is_alphabetic(c));
    cue.is(NEG) && (no_words || tight_gap(f, cue.end, a)) && !SPEAKERS.contains(f.sub(cue.start, cue.end))
}

/// What the words before (or right after) the number say.
struct Support {
    /// a phone cue names the number
    strong: bool,
    /// a phone cue, a near phone hint, or a postposed phone word
    hint: bool,
    /// the hint was a postposed phone word
    post: bool,
    /// end of the near phone hint
    h: Option<usize>,
    /// the plans the hint's language uses
    regions: Vec<&'static str>,
}

/// Judges the evidence before the candidate; `None` when a cue or word names another kind of number.
fn support(ctx: &PhoneCtx<'_>, candidate: &Candidate<'_>, cue: Option<&Cue>) -> Option<Support> {
    let f = &ctx.cues.folded;
    let (a, b) = (candidate.a, candidate.b);
    let strong = cue.is_some_and(|candidate| candidate.is("PHONE"));
    // "Order T. 48203917", "t. 5": "T." is a telephone label only as a capital opening its clause
    let h = ctx.hint(a).filter(|&h| ctx.short_label_ok(h, a));
    let count = ctx.neg(a);
    // "Kontonummer: 5402-7 318 694 225", "XYZ-code 07-604218", "tracking number 4821-7730-1956"
    if !strong && count.is_some_and(|count| h.is_none_or(|h| count >= h || COMPOUND.find_exact(f, count, h).is_some()))
    {
        return None;
    }
    // "part number 8840-221-07", "order no. ...": the hint belongs to an object word
    if let (Some(cue), Some(h)) = (cue, h) {
        if cue.is(NEG) && h > cue.end && COMPOUND.find_exact(f, cue.end, h).is_some() {
            return None;
        }
    }
    let hint = strong || h.is_some_and(|h| near(ctx.text, h, a) && !number_of(f, h, a) && !ctx.process_hint(h, a));
    let mut regions = match h {
        Some(h) if hint => ctx.cues.hint_regions(h),
        _ => vec![],
    };
    let mut support_found = Support { strong, hint, post: false, h, regions: vec![] };
    if !hint && count.is_none() {
        // "a 06 20 123 4567 számon", "beni 0501 234 56 78 ara"
        regions = hint_after(f, b);
        support_found.hint = !regions.is_empty();
        support_found.post = support_found.hint;
    }
    support_found.regions = regions;
    Some(support_found)
}

/// One unbroken run of digits: a phone only when plan-valid in a prefix layout after a hint, valid in the hint
/// language's plans after a verb of calling ("ring på 41234567", "bereiken op 0612345678") or a postposed phone
/// word, or after a "my number" label.
fn unbroken_run(ctx: &PhoneCtx<'_>, candidate: &Candidate<'_>, support: &Support, valid: bool, in_lang: bool) -> bool {
    let f = &ctx.cues.folded;
    let (raw, a) = (candidate.raw, candidate.a);
    if round_count(raw) {
        return false; // "the number of visitors was 14800000"
    }
    // only object pronouns, the preposition and a politeness word between the verb and the number ("ring mig på",
    // not "ring mig om sag 45671234": the number of a case)
    let verb =
        support.post || support.h.is_some_and(|h| ctx.cues.hint_is_verb(h) && CALL_GAP.find_exact(f, h, a).is_some());
    if !support.strong && date8(raw) {
        return false; // "Ring 31122024 kunder"
    }
    let generic = support.hint && (valid && BARE_PHONE.is_full_match(raw) || in_lang && verb);
    let Some(h) = support.h.filter(|_| support.hint) else { return generic };
    let Some((kind, start)) = ctx.cues.hint_label(h) else { return generic };
    if own_label(ctx, h, a, raw, &support.regions) {
        return true;
    }
    // a possessive adds to the plain number word inside it, it does not replace it: "il mio numero 3287766554" is
    // masked as "il numero 3287766554" is, unless it is German "mit Nr." ("Artikel mit Nr. 61728394")
    generic && kind == HintLabel::Own && OWN_GAP.find_exact(f, h, a).is_some() && MIT.find_exact(f, start, h).is_none()
}

/// Unbroken digits after a possessive "my number" (valid as written in the phrase's language) or after a short
/// mobile label (a mobile number in the label's plans): "Mano numeris 861248273", "Moje číslo je 777123894", "mob
/// 28473615". Between the label and the number only a copula and / or a colon may stand.
fn own_label(ctx: &PhoneCtx<'_>, h: usize, a: usize, raw: &str, regions: &[&str]) -> bool {
    let f = &ctx.cues.folded;
    let Some((kind, start)) = ctx.cues.hint_label(h) else { return false };
    let Some(gap) = OWN_GAP.find_exact(f, h, a) else { return false };
    if MIT.find_exact(f, start, h).is_some() {
        // Danish / Norwegian "mit nummer" is German "with number" too: "my number" only with the copula "er"
        if gap.named("cop").map(|(x, y)| f.sub(x, y)) != Some("er") {
            return false;
        }
    } else if !(kind == HintLabel::Own && f.slice(h, a).iter().any(|&c| !is_space(c)))
        && CLAUSE_OPEN.find(ctx.text, 0, start).is_none()
    {
        // a short mobile label, or a possessive with nothing after it, must open its clause ("The mob 07123456789
        // strong ...", "see kom. 601234567")
        return false;
    }
    if kind == HintLabel::Mobile {
        mobile_in(raw, regions)
    } else {
        written_in(raw, regions)
    }
}

/// Is the candidate `a..b` a national-format phone number?
fn judge(ctx: &PhoneCtx<'_>, a: usize, b: usize) -> bool {
    let c = Candidate::new(ctx.text, a, b);
    let groups = &c.groups;
    // a phone never ends in a one-digit group (bank accounts "417-3-80926-5" do)
    if !DIGITS.contains(&c.digits()) || groups.len() > 1 && groups[groups.len() - 1].chars().count() == 1 {
        return false;
    }
    if ctx.overlaps_validated(a, b) {
        return false;
    }
    if dated_or_counted(ctx, &c) {
        return false;
    }
    let layout = standing_layout(&c);
    let cue = ctx.cue(a);
    if let Some(cue) = &cue {
        if neg_labels(ctx, cue, a) || !(cue.is("PHONE") || cue.is(NEG) || cue.is("UK_POSTCODE")) {
            return false; // a negative or an identifier cue names this value
        }
    }
    let strong = cue.as_ref().is_some_and(|c| c.is("PHONE"));
    if !strong && id_shape(c.raw, groups) {
        return false;
    }
    let Some(s) = support(ctx, &c, cue.as_ref()) else { return false };
    if layout == Some(Layout::Nanp) {
        return true;
    }
    let (valid, possible) = valid_or_possible(c.raw);
    if ctx.cues.strict() && valid {
        return true; // the strict rule switches: a number valid in one of the plans needs no phone word
    }
    let in_regions = |s: &Support| !s.regions.is_empty() && written_in(c.raw, &s.regions);
    if let Some(own) = layout.and_then(Layout::regions) {
        return valid_in(c.raw, own) || s.hint && (valid || in_regions(&s));
    }
    // a hint also names the plan(s) of its language ("pod numerem" -> PL, "ring på" -> DK / NO / SE)
    let in_lang = s.hint && in_regions(&s);
    if layout.is_some() {
        return valid || in_lang || s.strong && possible;
    }
    if groups.len() > 1 {
        return s.hint && valid || in_lang || s.strong && possible;
    }
    unbroken_run(ctx, &c, &s, valid, in_lang)
}

/// The separators inside the candidate `a..b`, left to right, as the rule `phone.sep_pos` finds them: " - ", a
/// space, or the empty position right after ')' (not at `a`).
fn separator_cuts(text: &Text, a: usize, b: usize) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let mut out = vec![];
    let mut p = a;
    while p <= b {
        if p + 3 <= b && ch[p..p + 3] == [' ', '-', ' '] {
            out.push((p, p + 3));
            p += 3;
        } else if p < b && ch[p] == ' ' {
            out.push((p, p + 1));
            p += 1;
        } else {
            if p > a && ch[p - 1] == ')' {
                out.push((p, p));
            }
            p += 1;
        }
    }
    out
}

/// The spans tried for the candidate at `a..b`, in order: the whole run, the run without a date or time glued in
/// front ("12.03.2024 0612345678"), and the run without a short group behind ("0612345678 12").
fn spans(text: &Text, a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut out = vec![(a, b)];
    let cuts = separator_cuts(text, a, b);
    out.extend(cuts.iter().take(3).filter(|&&(s, _)| DATE_HEAD.find_exact(text, a, s).is_some()).map(|&(_, e)| (e, b)));
    if cuts.len() >= 2 {
        let (s, e) = cuts[cuts.len() - 1];
        if b - e <= 4 {
            out.push((a, s));
        }
    }
    out
}

/// The national-format phone numbers of `text`, then the international numbers named as phones outside their plan.
/// `taken` holds the matches of the finders that ran before.
pub fn national_phones(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    let mut out = vec![];
    // every candidate, national or international, has at least MIN_DIGITS digits
    if text.chars().iter().filter(|&&c| is_decimal(c)).count() < MIN_DIGITS {
        return out;
    }
    let ctx = PhoneCtx::new(text, cues, taken);
    for m in NAT.find_all(text, 0, text.len()) {
        let (a, b) = (m.start, m.end);
        if b - a < MIN_DIGITS || text.slice(a, b).iter().filter(|&&c| is_digit(c)).count() < MIN_DIGITS {
            continue;
        }
        for (x, y) in spans(text, a, b) {
            let first = text.ch(x);
            if first == ')' || !is_digit(first) && first != '(' {
                continue;
            }
            if judge(&ctx, x, y) {
                let value: String = text.slice(x, y).iter().filter(|c| c.is_ascii_digit()).collect();
                out.push(Match::new(x, ext_end(text, y), "PHONE", value, Reason::Pattern));
                break;
            }
        }
    }
    if may_hold_intl(text) {
        let named = named_intl_phones(&ctx, &out);
        out.extend(named);
    }
    out
}

/// The national-format phones and the named international numbers ([`national_phones`]).
#[derive(Debug)]
pub struct NationalPhones;

impl Detector for NationalPhones {
    fn name(&self) -> &'static str {
        "national_phones"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        national_phones(text, cues, taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones(s: &str) -> Vec<(String, String)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        national_phones(&t, &cues, &[]).into_iter().map(|m| (t.sub(m.start, m.end).to_string(), m.value)).collect()
    }

    fn found(s: &str) -> bool {
        !phones(s).is_empty()
    }

    #[test]
    fn national_layouts_stand_on_their_own() {
        assert_eq!(phones("Ring 020 7946 0958 today"), [("020 7946 0958".into(), "02079460958".into())]);
        assert!(found("Office (212) 555-0187."));
        assert!(found("Kontakt 8 (495) 123-45-67"));
        assert!(found("ring 41 23 45 67"));
        assert!(found("móvil 612 345 678"));
    }

    #[test]
    fn unseparated_digits_need_a_hint() {
        assert!(!found("Ref 0612345678 attached"));
        assert!(found("Tel: 0612345678"));
        assert!(found("bereiken op 0612345678"));
        assert!(!found("ring mig om sag 45671234"));
    }

    #[test]
    fn dates_amounts_and_ranges_are_not_phones() {
        assert!(!found("Tel: 12.03.2024"));
        assert!(!found("call 0612 345 678 EUR"));
        assert!(!found("open 0930-1830 daily, call 4500-4599"));
        assert!(!found("Tirage du loto : 05 14 22 31 47"));
    }

    #[test]
    fn object_words_and_identifier_cues_win() {
        assert!(!found("order 0612345678"));
        assert!(!found("tracking number 4821-7730-1956"));
        assert!(!found("IBAN 0612 3456 78"));
        assert!(!found("SSN 123-45-6789"));
    }

    #[test]
    fn own_number_labels() {
        assert!(found("Mano numeris 861248273"));
        assert!(found("Moje číslo je 777123894"));
        assert!(!found("Moje číslo objednávky je 777123894"));
        assert!(found("mob 28473615"));
        assert!(!found("Artikel mit Nr. 61728394"));
    }

    #[test]
    fn separator_cuts_follow_the_rule() {
        let rule: LazyRx = rule!("phone.sep_pos");
        for s in ["(0) 12 - 34 56", "(01)234 5", "12 - 34", "1  2", "(12)(34) 5", "x)12 - (3)", "12 -34", "-  - 1)"] {
            let t = Text::new(s);
            for a in 0..t.len() {
                let want: Vec<(usize, usize)> = rule
                    .find_all(&t, a, t.len())
                    .iter()
                    .filter(|x| x.end > x.start || x.start > a)
                    .map(|x| (x.start, x.end))
                    .collect();
                assert_eq!(separator_cuts(&t, a, t.len()), want, "{s:?} from {a}");
            }
        }
    }

    #[test]
    fn extensions_and_date_heads() {
        assert_eq!(phones("Tel. 020 7946 0958 ext. 21")[0].0, "020 7946 0958 ext. 21");
        assert_eq!(phones("12.03.2024 020 7946 0958")[0].0, "020 7946 0958");
    }

    #[test]
    fn named_international_numbers_follow() {
        assert_eq!(phones("call us at +44 20 7946 095"), [("+44 20 7946 095".into(), "+44207946095".into())]);
    }
}
