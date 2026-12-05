//! Passport and driving-licence numbers after a document noun: in the same clause, in the answer of the next
//! dialogue turn, or in a "number" field of the block the noun heads.
use super::{compact, doc_value_ok, DOC_SEPARATORS, DOC_VALUE, DRIVING, NOT_DOCUMENT, PASSPORT};
use crate::detectors::context::{sentence, EXAMPLE, FIRST_PERSON};
use crate::detectors::{GrowingSpans, LengthIndex, Match, Reason};
use crate::matching::{Rx, RxMatch};
use crate::text::chars::{all_digits, is_alphanumeric, is_decimal};
use crate::text::Text;
use std::sync::LazyLock;

/// A GB driving licence number (DVLA): 5 surname characters, 6 birth-date digits, 2 initials, a digit, 2 check
/// characters.
static GB_LICENCE: LazyLock<Rx> = crate::rule!("document.gb_dl");
/// The noun is a field name or another permit: "`license_exp`=", "license key", "permis de construire".
static CUE_FIELD: LazyLock<Rx> = crate::rule!("document.cue_field");
static QUESTION: LazyLock<Rx> = crate::rule!("document.dialog_q");
/// A request the next turn answers: "írja be az útlevelek számát".
static ASK_NUMBER: LazyLock<Rx> = crate::rule!("document.ask_number");
/// The speaker, a bracketed time and a few words opening a dialogue turn ("Misafir: Evet, ").
static TURN_PREFIX: LazyLock<Rx> = crate::rule!("document.turn_prefix");
/// A "number" field of a block: "Številka: 518204736".
static NUMBER_FIELD: LazyLock<Rx> = crate::rule!("document.number_field");
/// The gap allowed after a short noun: punctuation and a number word.
static TIGHT_SHORT: LazyLock<Rx> = crate::rule!("document.tight_short");
/// The gap allowed after a short noun before a long value: a few words.
static LOOSE_SHORT: LazyLock<Rx> = crate::rule!("document.loose_short");
/// A word right after a digit-only value ("pass 31415926 checks").
static WORD_AFTER: LazyLock<Rx> = crate::rule!("document.word_after");
/// A separator or a number word that binds a short noun to its value.
static GAP_NUMBER_MARK: LazyLock<Rx> = crate::rule!("document.gap_number_mark");

/// A clause holds the value at most this far after the noun.
const CLAUSE: usize = 50;
/// The longest gap between a noun and its value in the same clause.
const MAX_GAP: usize = 45;
/// A noun this short ("pas", "VP", "dl") needs its value right after it.
const SHORT_NOUN: usize = 5;

/// A document noun in the folded text.
struct Cue {
    start: usize,
    end: usize,
    kind: &'static str,
}

/// A candidate value; `gap` is the text between the noun and a value in the same clause.
struct Candidate<'t> {
    m: RxMatch,
    gap: Option<&'t str>,
}

pub(super) fn find(text: &Text, folded: &Text, found: &[Match], prior: &[Match]) -> Vec<Match> {
    let n = folded.len();
    let mut cues: Vec<Cue> =
        PASSPORT.find_all(folded, 0, n).iter().map(|m| Cue { start: m.start, end: m.end, kind: "PASSPORT" }).collect();
    cues.extend(DRIVING.find_all(folded, 0, n).iter().map(|m| Cue {
        start: m.start,
        end: m.end,
        kind: "DRIVER_LICENSE",
    }));
    if cues.is_empty() {
        return vec![];
    }
    cues.sort_by_key(|c| (c.start, c.end, c.kind));
    let earlier = LengthIndex::new(found.iter().chain(prior).map(|m| (m.start, m.end)));
    let mut added = GrowingSpans::default();
    let mut out: Vec<Match> = vec![];
    for cue in &cues {
        let (s, e) = (cue.start, cue.end);
        if NOT_DOCUMENT.is_match_in(folded, s.saturating_sub(25), n.min(e + 25))
            || CUE_FIELD.find_anchored(folded, e, n).is_some()
        {
            continue;
        }
        let noun_len = e - s;
        for c in candidates(text, folded, cue) {
            let longer_seen = |a, b| earlier.overlaps_at_least(a, b, b - a) || added.overlaps_at_least(a, b, b - a);
            if let Some(m) = accept(text, folded, cue, noun_len, &c, longer_seen) {
                added.insert(m.start, m.end);
                out.push(m);
                break;
            }
        }
    }
    out
}

/// The values a noun may introduce, in the order they are tried.
fn candidates<'t>(text: &'t Text, folded: &Text, cue: &Cue) -> Vec<Candidate<'t>> {
    let ch = text.chars();
    let e = cue.end;
    let lim = text.len().min(e + CLAUSE);
    let nl = Some(text.line_end(e)).filter(|&p| p < text.len());
    let clause_end = nl.filter(|&p| p <= lim).unwrap_or(lim);
    let mut out = vec![];
    let licence = if cue.kind == "DRIVER_LICENSE" { GB_LICENCE.find(text, e, clause_end) } else { None };
    if let Some(m) = licence.or_else(|| DOC_VALUE.find(text, e, clause_end)) {
        let gap = text.sub(e, m.start);
        out.push(Candidate { m, gap: Some(gap) });
    }
    let Some(nl) = nl else { return out };
    let rest = &ch[e..nl];
    if QUESTION.find(text, e, nl).is_some()
        || !has_word(rest)
        || ASK_NUMBER.find_anchored(folded, e, folded.len()).is_some()
    {
        // the answer opens the next line: "– Ee, K5038127." / "客户：EK6019384。"
        let line_end = text.line_end(nl + 1);
        let prefix = TURN_PREFIX.find_anchored(text, nl + 1, line_end).map_or(0, |m| m.end - (nl + 1));
        if let Some(m) = DOC_VALUE.find_anchored(text, nl + 1 + prefix, text.len()) {
            out.push(Candidate { m, gap: None });
        }
        let without_colons: Vec<char> = rest.iter().copied().filter(|&c| c != ':').collect();
        if !has_word(&without_colons) {
            // a heading: a "number" field within the next 3 lines
            let mut end3 = nl;
            for _ in 0..3 {
                end3 = text.line_end(end3 + 1);
            }
            if let Some(field) = NUMBER_FIELD.find(folded, nl, end3) {
                if let Some(m) = DOC_VALUE.find_anchored(text, field.end, text.len()) {
                    out.push(Candidate { m, gap: None });
                }
            }
        }
    }
    out
}

/// Three letters in a row.
fn has_word(s: &[char]) -> bool {
    s.windows(3).any(|w| w.iter().all(|&c| is_alphanumeric(c) && !is_decimal(c)))
}

/// The match for candidate `c`, or None when the value is not the document's.
fn accept(
    text: &Text,
    folded: &Text,
    cue: &Cue,
    noun_len: usize,
    candidate: &Candidate<'_>,
    longer_seen: impl Fn(usize, usize) -> bool,
) -> Option<Match> {
    let (a, b) = (candidate.m.start, candidate.m.end);
    let value = text.sub(a, b);
    let gb_licence = cue.kind == "DRIVER_LICENSE" && GB_LICENCE.is_full_match(value);
    if !(doc_value_ok(value) || gb_licence) {
        return None;
    }
    let short_noun = noun_len <= SHORT_NOUN;
    if let Some(gap) = candidate.gap {
        if gap.chars().any(is_decimal) || gap.chars().count() > MAX_GAP {
            return None;
        }
        let long_value = value.chars().filter(|&ch| is_alphanumeric(ch)).count() >= 8;
        if short_noun && !(TIGHT_SHORT.is_full_match(gap) || long_value && LOOSE_SHORT.is_full_match(gap)) {
            return None; // a short noun only right before its value, or with a few words before a long one
        }
    }
    if longer_seen(a, b) {
        return None;
    }
    let assign = |g: &str| g.contains([':', '：', '=', '#', '№']);
    let digits_only = all_digits(value.chars());
    if digits_only
        && WORD_AFTER.find_anchored(text, b, b + 6).is_some()
        && !candidate.gap.is_some_and(|g| !g.is_empty() && assign(g))
    {
        return None; // "pass 31415926 checks": a counted quantity
    }
    let lower_word_after = b + 1 < text.len() && text.ch(b) == ' ' && text.ch(b + 1).is_ascii_lowercase();
    if short_noun && candidate.gap.is_some_and(|g| !GAP_NUMBER_MARK.is_match_str(g)) && lower_word_after {
        return None; // "Pass 30571946 to the function": a verb, not the document
    }
    let n = folded.len();
    if CUE_FIELD.find_anchored(folded, b, n).is_some() || CUE_FIELD.find(folded, b, n.min(b + 4)).is_some() {
        return None;
    }
    let (ss, se) = sentence(text, a, b, 160, 80, true);
    if EXAMPLE.is_match_in(folded, ss, se) && !FIRST_PERSON.is_match_in(folded, ss, se) {
        return None;
    }
    Some(Match::new(a, b, cue.kind, compact(value, &DOC_SEPARATORS), Reason::Context))
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn docs(s: &str) -> Vec<(&'static str, String)> {
        run(s).into_iter().filter(|(k, _)| *k != "LICENSE_PLATE").collect()
    }

    #[test]
    fn a_number_in_the_same_clause() {
        assert_eq!(docs("Passaport: X4827135"), [("PASSPORT", "X4827135".to_owned())]);
        assert_eq!(docs("Prawo jazdy nr 00123/12/1234"), [("DRIVER_LICENSE", "00123121234".to_owned())]);
        assert_eq!(docs("driving licence MORGA753116SM9IJ"), [("DRIVER_LICENSE", "MORGA753116SM9IJ".to_owned())]);
    }

    #[test]
    fn a_short_noun_needs_its_value_right_after() {
        assert_eq!(docs("pas 70315826").len(), 1);
        assert!(docs("pas jest w szufladzie od lat 70315826").is_empty());
        assert!(docs("Pass 30571946 to the function").is_empty(), "a verb");
        assert!(docs("pass 31415926 checks").is_empty(), "a counted quantity");
    }

    #[test]
    fn the_answer_in_the_next_turn() {
        assert_eq!(docs("Agent: Passport number?\nGuest: Yes, R7051826."), [("PASSPORT", "R7051826".to_owned())]);
    }

    #[test]
    fn a_number_field_under_a_heading() {
        let s = "Vozniško dovoljenje:\nIzdala: UE Ljubljana\nŠtevilka: 518204736";
        assert_eq!(docs(s), [("DRIVER_LICENSE", "518204736".to_owned())]);
    }

    #[test]
    fn other_licences_fields_and_examples_stay() {
        assert!(docs("software license 4829-1734-5521").is_empty());
        assert!(docs("license_exp=20291231").is_empty());
        assert!(docs("Passport example: X4827135").is_empty());
    }
}
