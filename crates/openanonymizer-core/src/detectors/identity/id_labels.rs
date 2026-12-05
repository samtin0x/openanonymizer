//! Document nouns and "ID number" labels that the cue table does not bind.
//!
//! This pass runs after every other rule and adds a match only where nothing is matched yet. It covers two ways
//! people name their own document number that the cue table misses:
//!
//! 1. document nouns: passport, identity card and driving licence nouns in the supported languages, with their
//!    case endings, followed by the value after at most a few filler words ("husk dit pas (204817395)", "pas s
//!    číslom ZT5039184", "henkilötodistus, jonka numero on ..."). Nouns that are also ordinary words (pass, pas,
//!    paso...) need a bracket, colon or number word before the value and no pass compound before them
//!    (boarding, season, ski pass...);
//! 2. "ID number" labels: "ID number", "personal ID", "număr ID", "číslo ID" and their translations, or a bare
//!    capitalised "ID" right after a possessive or personal qualifier ("my ID: VK3018842", "national ID"). Only
//!    letter-and-digit values (a document-number shape) are taken: a digit-only value after a label that names no
//!    document is as often a user, record or order number.
//!
//! Both share the vetoes of the cue path: a reference noun (order, invoice, ticket, session, device, member...)
//! in the three tokens before the label, a process noun that owns the number ("aanvraag voor een rijbewijs
//! (K5830TR)" is the application's number), dates, IPs, hex, system codes (EMP-4421), counts and units. Matching
//! runs on the folded text, which has the offsets of the text.

use crate::cues::Cue;
use crate::detectors::identity::binding::process_head;
use crate::detectors::identity::quantity::{quantity_after, round_count};
use crate::detectors::identity::LazyRx;
use crate::detectors::{DisjointSpans, Match, Reason, SpanIndex};
use crate::rule;
use crate::text::chars::{is_alphabetic, is_digit, is_upper};
use crate::text::Text;
use std::sync::Arc;

static REF: LazyRx = rule!("id_labels.ref");
static TOKENS_BEFORE: LazyRx = rule!("id_labels.tokens_before");
static TOKEN: LazyRx = rule!("id_labels.token");
static DGROUPS: LazyRx = rule!("id_labels.dgroups");
static DATEISH: LazyRx = rule!("id_labels.dateish");
static IPV4: LazyRx = rule!("id_labels.ipv4");
static HEXONLY: LazyRx = rule!("id_labels.hexonly");
static CODE_SEGMENT: LazyRx = rule!("id_labels.code_segment");
static UNIT_AFTER: LazyRx = rule!("id_labels.unit_after");
static DOC: LazyRx = rule!("id_labels.doc");
static GAP: LazyRx = rule!("id_labels.gap");
static WEAK_MARK: LazyRx = rule!("id_labels.weak_mark");
static WEAK_BLOCK: LazyRx = rule!("id_labels.weak_block");
static GEN: LazyRx = rule!("id_labels.gen");
static MARK: LazyRx = rule!("id_labels.mark");
static POSS: LazyRx = rule!("id_labels.poss");

/// What may stand between a label and its value's first character.
const OPENERS: &str = " \t\u{a0}\"'«“(";

/// What the value at a label must look like.
#[derive(Clone, Copy)]
struct Shape {
    /// The fewest digits of a digit-only value.
    min_digits: usize,
    /// Whether a digit-only value is taken at all.
    digits_only: bool,
}

/// After a document noun: a letter-and-digit number, or seven or more digits.
const DOCUMENT_VALUE: Shape = Shape { min_digits: 7, digits_only: true };
/// After an "ID number" label: a letter-and-digit number only.
const ID_VALUE: Shape = Shape { min_digits: 8, digits_only: false };

/// The identifier-shaped value starting at `p` (after optional spaces, a quote or an opening bracket), as its
/// span. A document number has 6-24 characters: capitals and digits with at least 4 digits, or, where `shape`
/// allows it, only digits, possibly in space-separated groups (the Portuguese BI is printed as 8 digits, a space
/// and its check digit).
fn value_at(text: &Text, folded: &Text, p: usize, shape: Shape) -> Option<(usize, usize)> {
    let q = (p..text.len()).find(|&i| !OPENERS.contains(text.ch(i))).unwrap_or(text.len().max(p));
    let score = |s: usize, e: usize| (text.slice(s, e).iter().filter(|&&c| is_digit(c)).count(), e - s);
    let token = TOKEN.find_anchored(text, q, text.len());
    let groups = DGROUPS.find_anchored(text, q, text.len());
    // the one with more digits, then the longer one; the token on a tie
    let found = match (token, groups) {
        (Some(t), Some(g)) if score(g.start, g.end) > score(t.start, t.end) => g,
        (Some(t), _) => t,
        (None, Some(g)) => g,
        (None, None) => return None,
    };
    let full = text.slice(found.start, found.end);
    let keep = full.len() - full.iter().rev().take_while(|c| ".-/".contains(**c)).count();
    let value = &full[..keep];
    let (s, e) = (found.start, found.start + keep);
    let nd = value.iter().filter(|&&c| is_digit(c)).count();
    let letters: Vec<char> = value.iter().copied().filter(|&c| is_alphabetic(c)).collect();
    let compact = value.iter().filter(|&&c| c != ' ').count();
    if !(6..=24).contains(&compact) || nd == 0 {
        return None;
    }
    if !letters.is_empty() {
        if nd < 4 || !letters.iter().all(|&c| is_upper(c)) || letters.len() > 12 {
            return None;
        }
    } else if !shape.digits_only || nd < shape.min_digits || nd > 20 {
        return None;
    }
    let vs: String = value.iter().collect();
    let vt = Text::new(&vs);
    let whole = |rx: &LazyRx| rx.find_exact(&vt, 0, vt.len()).is_some();
    if whole(&DATEISH) || whole(&IPV4) || whole(&HEXONLY) && !letters.is_empty() || CODE_SEGMENT.is_match(&vt) {
        return None;
    }
    if round_count(&vs) || quantity_after(folded, e) || UNIT_AFTER.find_anchored(text, e, text.len()).is_some() {
        return None;
    }
    // a decimal or a thousands group
    if e + 1 < text.len() && ",.".contains(text.ch(e)) && is_digit(text.ch(e + 1)) {
        return None;
    }
    Some((s, e))
}

/// A reference noun (order, ticket, session...) in the three tokens before `s` names another object.
fn reference_before(f: &Text, s: usize) -> bool {
    let before = Text::new(f.sub(s.saturating_sub(48), s));
    TOKENS_BEFORE.find(&before, 0, before.len()).is_some_and(|m| REF.is_match(&Text::new(m.as_str(&before))))
}

/// Values after a passport, identity card or driving licence noun.
fn doc_nouns(text: &Text, folded: &Text) -> Vec<Match> {
    let mut out = vec![];
    for found in DOC.find_all(folded, 0, folded.len()) {
        let (s, e) = (found.start, found.end);
        let mut kind = found.last_named_group().unwrap_or_default();
        if kind == "WEAK" {
            // a weak noun ("pass", "paso") needs a marker after it and no pass compound before it
            if WEAK_MARK.find_anchored(folded, e, folded.len()).is_none()
                || WEAK_BLOCK.find(folded, s.saturating_sub(20), s).is_some()
            {
                continue;
            }
            kind = "PASSPORT";
        }
        if reference_before(folded, s) {
            continue;
        }
        let Some(gap) = GAP.find_anchored(folded, e, folded.len()) else { continue };
        if gap.end - e > 36 {
            continue;
        }
        let Some((a, b)) = value_at(text, folded, gap.end, DOCUMENT_VALUE) else { continue };
        // "uw aanvraag voor een rijbewijs (K5830TR)" is the application's number
        if a - e > 40 || process_head(folded, &Cue::new(s, e, Arc::from(kind)), a) {
            continue;
        }
        out.push(Match::new(a, b, kind, text.sub(a, b), Reason::Context));
    }
    out
}

/// A bare "ID" is a person's identity document only after a possessive or a personal qualifier ("my ID:",
/// "national ID:"). A capitalised word before "(ID: X)" or a bare "ID:" at a line start is as often a product,
/// report, queue or ticket ("Dell Latitude (ID: ...)", "ID: INC0048213 / Status: open").
fn bare_id_owner(f: &Text, s: usize) -> bool {
    POSS.find(f, s.saturating_sub(30), s).is_some()
}

/// Letter-and-digit values after an "ID number" label, typed `NATIONAL_ID`.
fn generic_ids(text: &Text, f: &Text) -> Vec<Match> {
    let mut out = vec![];
    for m in GEN.find_all(f, 0, f.len()) {
        let (s, e) = (m.start, m.end);
        if reference_before(f, s) {
            continue;
        }
        let mark = MARK.find_anchored(f, e, f.len());
        if m.last_named_group() == Some("bare") {
            // lower-case "id" and "id=" are code keys
            let Some(mk) = &mark else { continue };
            if !matches!(text.sub(s, e), "ID" | "Id") || mk.as_str(f).contains('=') || !bare_id_owner(f, s) {
                continue;
            }
        }
        let p = mark.map_or(e, |mk| mk.end);
        if let Some((a, b)) = value_at(text, f, p, ID_VALUE) {
            if a - e <= 12 {
                out.push(Match::new(a, b, "NATIONAL_ID", text.sub(a, b), Reason::Context));
            }
        }
    }
    out
}

/// The values of document nouns and "ID number" labels in `text` (`f`: its folded form) that overlap nothing in
/// `taken` nor each other.
pub fn label_ids(text: &Text, f: &Text, taken: &[Match]) -> Vec<Match> {
    if text.len() < 8 || !text.chars().iter().any(|&c| is_digit(c)) {
        return vec![];
    }
    let taken = SpanIndex::new(taken.iter().map(|t| (t.start, t.end)));
    let mut kept = DisjointSpans::default();
    let mut out = vec![];
    for m in doc_nouns(text, f).into_iter().chain(generic_ids(text, f)) {
        if m.end > m.start && !taken.overlaps(m.start, m.end) && !kept.overlaps(m.start, m.end) {
            kept.insert(m.start, m.end);
            out.push(m);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    fn find(s: &str) -> Vec<(usize, usize, String, String)> {
        let t = Text::new(s);
        let f = Text::new(&fold(s));
        label_ids(&t, &f, &[]).into_iter().map(|m| (m.start, m.end, m.kind, m.value)).collect()
    }

    fn kinds(s: &str) -> Vec<String> {
        find(s).into_iter().map(|m| m.2).collect()
    }

    #[test]
    fn a_document_noun_binds_its_number() {
        assert_eq!(find("husk dit pas (KR4417302)"), [(14, 23, "PASSPORT".into(), "KR4417302".into())]);
        assert_eq!(kinds("Reisepass Nummer C7T4417X2"), ["PASSPORT"]);
        assert_eq!(kinds("rijbewijs 5530417721"), ["DRIVER_LICENSE"]);
        assert_eq!(kinds("henkilokortti, jonka numero on 4417302X"), ["NATIONAL_ID"]);
    }

    #[test]
    fn a_weak_noun_needs_a_marker_and_no_pass_compound() {
        assert_eq!(kinds("pas nr. KR4417302"), ["PASSPORT"]);
        assert!(find("pas KR4417302").is_empty(), "no marker");
        assert!(find("boarding pass nr. KR4417302").is_empty(), "a boarding pass");
    }

    #[test]
    fn an_id_number_label_takes_letter_and_digit_values_only() {
        assert_eq!(find("ID number: VK3018842"), [(11, 20, "NATIONAL_ID".into(), "VK3018842".into())]);
        assert!(find("ID number: 30188425").is_empty(), "digits only");
    }

    #[test]
    fn a_bare_id_needs_an_owner_and_a_marker() {
        assert_eq!(kinds("my ID: VK3018842"), ["NATIONAL_ID"]);
        assert!(find("Ticket ID: VK3018842").is_empty(), "no owner");
        assert!(find("my id: VK3018842").is_empty(), "lower case");
        assert!(find("my ID= VK3018842").is_empty(), "a code key");
    }

    #[test]
    fn a_reference_noun_before_the_label_vetoes_it() {
        assert!(find("order passport no. KR4417302").is_empty());
    }

    #[test]
    fn value_shape_vetoes() {
        for s in [
            "passport no. 2024-05-17",   // a date
            "passport no. 192.168.10.4", // an IP address
            "passport no. EMP-4417302",  // a system code
            "passport no. 4417000",      // a round count
            "passport no. 4417302 km",   // a unit
            "passport no. 4417302,50",   // a decimal
            "passport no. kr4417302",    // lower-case letters
        ] {
            assert!(find(s).is_empty(), "{s:?}: {:?}", find(s));
        }
    }

    #[test]
    fn grouped_digits_are_one_value() {
        assert_eq!(find("bilhete de identidade 44173021 5"), [(22, 32, "NATIONAL_ID".into(), "44173021 5".into())]);
    }

    #[test]
    fn a_taken_span_blocks_the_value() {
        let s = "passport no. KR4417302";
        let (t, f) = (Text::new(s), Text::new(&fold(s)));
        assert!(label_ids(&t, &f, &[Match::new(13, 15, "X", "", Reason::Checksum)]).is_empty());
    }
}
