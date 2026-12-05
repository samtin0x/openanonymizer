//! Partly disclosed values next to an ID, account or card label, in every supported language: a masked run with
//! at least three visible digits ("*******5814", "**.***.627-K", "SE** **** **** **** **** 5170"), or the last
//! three to six characters after an "ends in / last four" phrase ("NHS number ends 6084", "末尾 7215").

use crate::cues::Cues;
use crate::detectors::identity::LazyRx;
use crate::detectors::payment::card::{CARD_WORD, NONPAY};
use crate::detectors::{DisjointSpans, Match, Reason, SpanIndex};
use crate::matching::{RxMatch, Split};
use crate::rule;
use crate::rules;
use crate::text::chars::{all_alphabetic, count_digits, is_all_upper};
use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

static MASK_RUN: LazyRx = rule!("partial.labelled_mask_run");
static ENDS: LazyLock<Split> =
    LazyLock::new(|| Split::of_rules("partial.labelled_ends", "partial.labelled_ends_other"));
static LAST: LazyRx = rule!("partial.labelled_last");
static YEAR: LazyRx = rule!("partial.labelled_year");
static UNIT_WORD: LazyRx = rule!("partial.labelled_unit_word");
static UNIT_CJK: LazyRx = rule!("partial.labelled_unit_cjk");
static ACCOUNT: LazyRx = rule!("iban.account");
static NONPAY_MORE: LazyRx = rule!("card.nonpay_more");

/// The mask characters of a labelled run (a short list, searched in order).
static MASK_CHARS: LazyLock<Vec<char>> = LazyLock::new(|| {
    rules::words::<Vec<String>>("partial.labelled_mask_chars").iter().filter_map(|s| s.chars().next()).collect()
});
/// Cue kinds that, nearest before a value, say it is not an ID (an object, a phone, a postcode, a series).
static NOT_ID_KINDS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("partial.labelled_not_id_kinds"));

/// How far before a masked run its label may stand.
const MASK_WINDOW: usize = 40;
/// How far before a last-N tail (or its phrase) its label may stand.
const TAIL_WINDOW: usize = 60;
/// The most characters between a phrase and its tail.
const TAIL_GAP: usize = 40;

/// The label kind nearest before `a`: `IBAN` (an account word), `CARD` (a card word) or `ID` (a cue of an
/// identifier kind). None when there is none, or a nearer cue names an object, a phone or a postcode.
fn kind_near(cues: &Cues, a: usize, window: usize) -> Option<&'static str> {
    let f = &cues.folded;
    let lo = a.saturating_sub(window);
    let mut best: Option<(usize, &'static str)> = None;
    let mut take = |end: usize, kind: &'static str| {
        if best.is_none_or(|(e, _)| end > e) {
            best = Some((end, kind));
        }
    };
    for m in ACCOUNT.find_all(f, lo, a) {
        take(m.end, "IBAN");
    }
    for m in CARD_WORD.find_all(f, lo, a) {
        take(m.end, "CARD");
    }
    if let Some(c) = cues.before(a, window) {
        if best.is_none_or(|(e, _)| c.end > e) {
            return match &*c.kind {
                "IBAN" => Some("IBAN"),
                "CARD" => Some("CARD"),
                k if NOT_ID_KINDS.contains(k) => None,
                _ => Some("ID"),
            };
        }
    }
    best.map(|(_, k)| k)
}

/// A non-payment card word (library, loyalty, gift, SIM, game, memory...) around `a..b`.
fn non_payment_near(f: &Text, a: usize, b: usize) -> bool {
    let (lo, hi) = (a.saturating_sub(80), (b + 20).min(f.len()));
    NONPAY.find(f, lo, hi).is_some() || NONPAY_MORE.find(f, lo, hi).is_some()
}

/// The ASCII characters a masked run consists of: mask characters, digits, capitals and separators.
static RUN_ASCII: LazyLock<[bool; 128]> = LazyLock::new(|| {
    let mut tab = [false; 128];
    for (c, slot) in (0u8..).zip(tab.iter_mut()) {
        let c = char::from(c);
        *slot = MASK_CHARS.contains(&c) || c.is_ascii_digit() || c.is_ascii_uppercase() || " .-/".contains(c);
    }
    tab
});

/// The masked runs of `text`. A run consists of mask characters, digits, capitals and single separators, so it
/// lies inside one stretch of such characters; only the stretches with three mask characters and three digits
/// (the fewest a run needs to count) are searched.
fn mask_runs(text: &Text) -> Vec<RxMatch> {
    let ch = text.chars();
    let ascii: &[bool; 128] = &RUN_ASCII;
    let in_run = |c: char| if c.is_ascii() { ascii[c as usize] } else { MASK_CHARS.contains(&c) };
    let mut out = vec![];
    let mut i = 0;
    while i < ch.len() {
        if !in_run(ch[i]) {
            i += 1;
            continue;
        }
        let start = i;
        let (mut masks, mut digits) = (0, 0);
        while i < ch.len() && in_run(ch[i]) {
            masks += usize::from(MASK_CHARS.contains(&ch[i]));
            digits += usize::from(ch[i].is_ascii_digit());
            i += 1;
        }
        if masks < 3 || digits < 3 {
            continue;
        }
        // the character after the stretch stays visible to the run's end check
        let search_end = (i + 1).min(ch.len());
        let mut p = start;
        while let Some(m) = MASK_RUN.find(text, p, search_end) {
            p = m.end;
            out.push(m);
        }
    }
    out
}

/// Labelled partly disclosed values in `text` (typed `ID_PARTIAL`, `IBAN_PARTIAL`, `CARD_PARTIAL`) that overlap
/// nothing in `taken`.
pub fn labelled_partials(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    let f = &cues.folded;
    let taken = SpanIndex::new(taken.iter().map(|t| (t.start, t.end)));
    let mut kept = DisjointSpans::default();
    let mut out: Vec<Match> = vec![];
    let mut add = |out: &mut Vec<Match>, a: usize, b: usize, kind: &str| {
        if !taken.overlaps(a, b) && !kept.overlaps(a, b) {
            kept.insert(a, b);
            out.push(Match::new(a, b, format!("{kind}_PARTIAL"), text.sub(a, b), Reason::Context));
        }
    };
    for found in mask_runs(text) {
        let edge = |c: &char| " .-/".contains(*c);
        let g = text.slice(found.start, found.end);
        let lead = g.iter().take_while(|c| edge(c)).count();
        let trail = g[lead..].iter().rev().take_while(|c| edge(c)).count();
        let value = &g[lead..g.len() - trail];
        let (a, b) = (found.start + lead, found.start + lead + value.len());
        let masks = value.iter().filter(|c| MASK_CHARS.contains(c)).count();
        let x_only = value.iter().all(|c| "xX0123456789 ".contains(*c)) && !value.contains(&'*');
        if masks < 3 || count_digits(value) < 3 || x_only && masks < 4 {
            continue;
        }
        let Some(mut kind) = kind_near(cues, a, MASK_WINDOW) else { continue };
        if kind == "CARD" && non_payment_near(f, a, b) {
            continue;
        }
        let head = &value[..value.len().min(2)];
        if all_alphabetic(head) && is_all_upper(head) {
            kind = "IBAN";
        }
        add(&mut out, a, b, kind);
    }
    for e in ENDS.find_all(f, 0, f.len()) {
        let Some(found) = LAST.find_anchored(text, e.end, text.len()) else { continue };
        let Some((a, b)) = found.group(1) else { continue };
        if a - e.end > TAIL_GAP || count_digits(text.slice(a, b)) < 3 {
            continue;
        }
        // a year ("the lease is ending in 2030"), or a quantity with its unit or noun ("ending 4170 million")
        let next = (b + 2).min(text.len());
        if YEAR.find_exact(text, a, b).is_some()
            || UNIT_WORD.find_anchored(text, b, next).is_some()
            || UNIT_CJK.find_anchored(text, b, next).is_some()
        {
            continue;
        }
        let Some(kind) = kind_near(cues, e.start + 1, TAIL_WINDOW).or_else(|| kind_near(cues, a, TAIL_WINDOW)) else {
            continue;
        };
        if kind == "CARD" && non_payment_near(f, a, b) {
            continue;
        }
        add(&mut out, a, b, kind);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(s: &str) -> Vec<(usize, usize, String, String)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        labelled_partials(&t, &cues, &[]).into_iter().map(|m| (m.start, m.end, m.kind, m.value)).collect()
    }

    fn kinds(s: &str) -> Vec<String> {
        find(s).into_iter().map(|m| m.2).collect()
    }

    #[test]
    fn a_masked_run_after_a_label() {
        assert_eq!(kinds("Personalausweis ******4417"), ["ID_PARTIAL"]);
        assert_eq!(kinds("Kontonummer ****4417"), ["IBAN_PARTIAL"]);
        assert_eq!(kinds("Kreditkarte **** 4417"), ["CARD_PARTIAL"]);
        assert_eq!(find("Kontonummer ****4417")[0].3, "****4417");
    }

    #[test]
    fn every_masked_run_is_found_and_ends_before_a_letter() {
        let spans = |s: &str| find(s).into_iter().map(|m| (m.0, m.1)).collect::<Vec<_>>();
        assert_eq!(spans("Kontonummer ****4417 und Konto ****4418"), [(12, 20), (31, 39)]);
        assert_eq!(spans("Konto: ****-****-4417 ok"), [(7, 21)]);
        assert!(find("Kontonummer ****4417a").is_empty(), "a letter right after the run");
    }

    #[test]
    fn a_masked_run_with_a_country_code_is_an_iban() {
        assert_eq!(kinds("Konto: DE** **** **** 4417 21"), ["IBAN_PARTIAL"]);
    }

    #[test]
    fn a_masked_run_needs_three_masks_three_digits_and_a_label() {
        assert!(find("Personalausweis **4417").is_empty(), "two masks");
        assert!(find("Personalausweis *****17").is_empty(), "two digits");
        assert!(find("noted ******4417").is_empty(), "no label");
        assert!(find("Personalausweis xxx4417").is_empty(), "x masks need four");
    }

    #[test]
    fn a_non_payment_card_is_vetoed() {
        assert!(find("gift card **** 4417").is_empty());
    }

    #[test]
    fn the_tail_after_an_ends_in_phrase() {
        assert_eq!(find("my account number ends with 44172"), [(28, 33, "IBAN_PARTIAL".into(), "44172".into())]);
        assert_eq!(kinds("Ausweisnummer endet auf 4417"), ["ID_PARTIAL"]);
    }

    #[test]
    fn a_tail_that_is_a_year_or_a_quantity_is_vetoed() {
        assert!(find("account contract ending in 2030").is_empty(), "a year");
        assert!(find("account balance ending 4170 million").is_empty(), "a quantity");
        assert!(find("account ending 41").is_empty(), "too few digits");
    }

    #[test]
    fn a_taken_span_blocks_the_value() {
        let t = Text::new("Kontonummer ****4417");
        let cues = Cues::new(&t, (2026, 1, 15), false);
        let taken = [Match::new(14, 20, "X", "", Reason::Checksum)];
        assert!(labelled_partials(&t, &cues, &taken).is_empty());
    }
}
