//! Cue binding: whether a cue labels the value after it, or another object between them (a clause, a process
//! or a different label).

use crate::cues::{Cue, Cues, NEG};
use crate::detectors::identity::acronym::acronym_gap_ok;
use crate::detectors::identity::{LazyRx, LazySet, CLAUSE_OPEN, CUE_WINDOW};
use crate::matching::RxMatch;
use crate::rule;
use crate::rules;
use crate::text::chars::{self, is_alphabetic, is_alphanumeric};
use crate::text::Text;
use std::sync::LazyLock;

static CLAUSE: LazyRx = rule!("identity.clause");
static SHORT_ABBR: LazyRx = rule!("identity.short_abbr");
pub(crate) static NUM_STEM: LazyRx = rule!("identity.num_stem");
pub(crate) static WORD: LazyRx = rule!("identity.word");
static JUDGED: LazyRx = rule!("identity.judged");
pub(crate) static PROC_WORD: LazyRx = rule!("identity.proc_word");
static PROC_BEFORE: LazyRx = rule!("identity.proc_before");
static PROC_COMPOUND: LazyRx = rule!("identity.proc_compound");
static PREP_END: LazyRx = rule!("identity.prep_end");
pub(crate) static PLACE: LazyRx = rule!("identity.place");
static INS_GENERIC: LazyRx = rule!("identity.ins_generic");
static INS_PERSONAL: LazyRx = rule!("identity.ins_personal");
static POLICY: LazyRx = rule!("identity.policy");
static GENERIC_LABEL: LazyRx = rule!("identity.generic_label");
static FIELD_END: LazyRx = rule!("identity.field_end");
static FILLER: LazySet = set!("identity.filler");
static AND: LazySet = set!("identity.and");
static GENITIVE: LazySet = set!("identity.genitive");

/// The shortest run that blocks a cue from binding across it.
const MIN_BLOCKER_LEN: usize = 5;

/// A blocker run of `MIN_BLOCKER_LEN`+ characters lying inside `lo..hi`. `blockers` is sorted, so only the runs
/// starting in `lo..=hi` are looked at.
pub(crate) fn blocked(blockers: &[(usize, usize)], lo: usize, hi: usize) -> bool {
    debug_assert!(blockers.is_sorted());
    let from = blockers.partition_point(|&(x, _)| x < lo);
    blockers[from..].iter().take_while(|&&(x, _)| x <= hi).any(|&(x, y)| y <= hi && y - x >= MIN_BLOCKER_LEN)
}

fn filler(w: &str) -> bool {
    w.chars().count() <= 2 || FILLER.contains(w) || number_word(w)
}

/// A word for "number" or one of its abbreviations.
pub(crate) fn number_word(w: &str) -> bool {
    NUM_STEM.is_full_match(w) && w.chars().count() <= 9 || matches!(w, "nro" | "num" | "nbr" | "cis")
}

/// Whether `p` is inside parentheses opened after `x` and closed before `a`.
fn in_aside(text: &Text, x: usize, p: usize, a: usize) -> bool {
    match last_index_of(text, '(', x, p) {
        Some(o) => first_index_of(text, ')', o, p).is_none() && first_index_of(text, ')', p, a).is_some(),
        None => false,
    }
}

/// The last position of `c` in `a..b` of `t`.
fn last_index_of(t: &Text, c: char, a: usize, b: usize) -> Option<usize> {
    (a..b.min(t.len())).rev().find(|&k| t.ch(k) == c)
}

/// The first position of `c` in `a..b` of `t`.
fn first_index_of(t: &Text, c: char, a: usize, b: usize) -> Option<usize> {
    (a..b.min(t.len())).find(|&k| t.ch(k) == c)
}

fn other_label(text: &Text, f: &Text, x: usize, a: usize) -> bool {
    let mut last: Option<RxMatch> = None;
    for m in CLAUSE.find_all(text, x, a) {
        if f.ch(m.start) == '.' && SHORT_ABBR.find(f, x, m.start).is_some() {
            continue;
        }
        if f.ch(m.start) == ':' && f.sub(m.end, a).trim_matches(|c| " \t#№=-".contains(c)).is_empty() {
            continue;
        }
        if in_aside(text, x, m.start, a) {
            continue;
        }
        last = Some(m);
    }
    let Some(last) = last else { return false };
    if f.ch(last.start) == ',' && f.sub(x, last.start).trim_matches(|c| " \t\"'".contains(c)).is_empty() {
        let pre = f.sub(0, a).trim_end_matches(|c| " \t\"'".contains(c));
        if pre.ends_with(':') || pre.ends_with('=') {
            return false;
        }
    }
    let words: Vec<String> = WORD
        .find_all(f, last.end, a)
        .iter()
        .filter(|w| {
            let s = w.as_str(f);
            JUDGED.is_full_match(s) && !(chars::is_all_upper(text.slice(w.start, w.end)) && s.chars().count() <= 5)
        })
        .map(|w| w.as_str(f).to_string())
        .collect();
    if words.iter().all(|w| filler(w)) {
        return false;
    }
    let k = (0..words.len()).rev().find(|&i| number_word(&words[i]));
    if let Some(k) = k {
        if words[k + 1..].iter().all(|w| filler(w)) && (k == 0 || filler(&words[k - 1])) {
            return false;
        }
    }
    true
}

/// Whether the number at `a` belongs to a process (application, appointment, fee...) or a policy named with the
/// cue, not to the document the cue names.
pub(crate) fn process_head(f: &Text, cue: &Cue, a: usize) -> bool {
    let cue_words: Vec<String> = WORD.find_all(f, cue.start, cue.end).iter().map(|w| w.as_str(f).to_string()).collect();
    let last = match cue_words.last() {
        Some(word) if is_alphabetic(f.ch(cue.end - 1)) => word.clone(),
        _ => String::new(),
    };
    let lt = Text::new(&last);
    let ln = lt.len();
    if ln > 6 && (3..ln - 3).any(|k| PROC_COMPOUND.find_exact(&lt, k, ln).is_some()) {
        return true;
    }
    let found = WORD.find_all(f, cue.end, a);
    let words: Vec<String> = found.iter().map(|w| w.as_str(f).to_string()).collect();
    if words.iter().any(|w| AND.contains(w)) {
        return false;
    }
    if !words.is_empty()
        && PROC_WORD.is_full_match(&words[0])
        && f.sub(cue.end, found[0].start).trim_matches(|c| " \t-".contains(c)).is_empty()
        && !cue_words.iter().any(|w| number_word(w))
    {
        return true;
    }
    let m = if !cue_words.is_empty() && !number_word(&cue_words[0]) {
        PROC_BEFORE.find(f, cue.start.saturating_sub(80), cue.start)
    } else {
        None
    };
    if let Some(m) = m {
        let (_, he) = m.named("head").expect("the process rules always capture the head word");
        if !f.sub(he, cue.start).trim_matches(|c| " \t'".contains(c)).is_empty()
            || PREP_END.find(f, m.start.saturating_sub(12), m.start).is_none()
        {
            return true;
        }
    }
    let cue_text = f.sub(cue.start, cue.end);
    let rest: Vec<&String> = words.iter().filter(|w| !GENITIVE.contains(*w)).collect();
    INS_GENERIC.is_match_str(cue_text)
        && !INS_PERSONAL.is_match_str(cue_text)
        && !rest.is_empty()
        && POLICY.is_full_match(rest[0])
}

pub(crate) fn own_label_before(f: &Text, a: usize) -> bool {
    // only the words of the value's own clause count: those after the last clause opening in the 48 characters
    // before it
    let s = a.saturating_sub(48);
    let mut m: Option<RxMatch> = None;
    for x in CLAUSE_OPEN.find_all(f, s, a) {
        m = Some(x);
    }
    let from = m.as_ref().map_or(s, |x| x.end);
    let words: Vec<String> = WORD.find_all(f, from, a).iter().map(|w| w.as_str(f).to_string()).collect();
    if let Some(l) = words.last() {
        if PROC_WORD.is_full_match(l) && !PLACE.is_full_match(l) {
            return true;
        }
    }
    for (i, w) in words.iter().enumerate() {
        if number_word(w)
            && (i > 0 && PROC_WORD.is_full_match(&words[i - 1])
                || words[i + 1..words.len().min(i + 3)].iter().any(|x| PROC_WORD.is_full_match(x)))
        {
            return true;
        }
    }
    false
}

pub(crate) fn names_other(text: &Text, f: &Text, cue: &Cue, a: usize) -> bool {
    other_label(text, f, cue.end, a) || process_head(f, cue, a)
}

pub(crate) fn call_between(cues: &Cues, x: usize, y: usize) -> bool {
    let ends = cues.call_verbs();
    ends.partition_point(|&p| p <= y).checked_sub(1).is_some_and(|i| ends[i] > x)
}

pub(crate) fn bound_cue(
    text: &Text,
    cues: &Cues,
    a: usize,
    blockers: &[(usize, usize)],
    b: Option<usize>,
) -> Option<Cue> {
    let cue = cues.before(a, CUE_WINDOW)?.clone();
    let bad = crosses_field(text, cue.end, a)
        || blocked(blockers, cue.end, a)
        || !cue.is(NEG) && !acronym_gap_ok(text, &cues.folded, &cue, a, b, cues)
        || !cue.is(NEG)
            && !cue.is("PHONE")
            && (call_between(cues, cue.end, a) || names_other(text, &cues.folded, &cue, a));
    if bad {
        None
    } else {
        Some(cue)
    }
}

pub(crate) fn crosses_field(text: &Text, x: usize, y: usize) -> bool {
    let seg = Text::new(text.sub(x, y));
    let mut parts: Vec<String> = vec![];
    let mut last = 0;
    for m in FIELD_END.find_all(&seg, 0, seg.len()) {
        parts.push(seg.sub(last, m.start).to_string());
        last = m.end;
    }
    parts.push(seg.sub(last, seg.len()).to_string());
    parts[1..].iter().any(|p| GENERIC_LABEL.replace_all(p, "").chars().any(is_alphanumeric))
}
