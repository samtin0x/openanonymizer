//! Bare identification-number labels and series values ("series AB number 123456").

use crate::cues::{Cue, Cues};
use crate::detectors::identity::{LazyRx, ALNUM_DOCS, CLAUSE_OPEN, TIGHT};
use crate::matching::RxMatch;
use crate::text::chars;
use crate::text::Text;
use crate::{rule, rx};
use std::sync::Arc;

static SERIES_GAP: LazyRx = rule!("contextual.series_gap");
static SERIES_AFTER: LazyRx = rule!("contextual.series_after");
static SERIES_DIGITS: LazyRx = rule!("contextual.series_digits");
static ID_LABEL_OWNER: LazyRx = rule!("contextual.id_label_owner");
static ID_LABEL_DET: LazyRx = rule!("contextual.id_label_det");
static WORD_TAIL: LazyRx = rx!(r"[^[^\p{L}\p{N}_]_]+", followed_by r"\n?\z");

pub(crate) fn series(text: &Text, cues: &Cues, cue: &Cue, a: usize, b: usize) -> Option<RxMatch> {
    if !(a > cue.end && a - cue.end <= 40) || SERIES_DIGITS.find_exact(text, a, b).is_none() {
        return None;
    }
    if cue.is("ID_SERIES") {
        let doc = cues.before(cue.start, 3)?;
        if !ALNUM_DOCS.contains(&*doc.kind)
            || !text.sub(doc.end, cue.start).trim_matches(|c| " \t,:".contains(c)).is_empty()
        {
            return None;
        }
        return SERIES_AFTER.find_exact(text, cue.end, a);
    }
    if ALNUM_DOCS.contains(&*cue.kind) {
        SERIES_GAP.find_exact(text, cue.end, a)
    } else {
        None
    }
}

/// Does offset `i` open its line or clause? Not after a hyphen joined to a word (a compound), and not after the
/// period of an abbreviation or of a short ordinal number, which ends no clause.
pub(crate) fn opens_clause(text: &Text, i: usize) -> bool {
    let Some(found) = CLAUSE_OPEN.find(text, 0, i) else { return false };
    let j = found.start;
    if j == 0 && (text.is_empty() || !"\n.!?;,:([-–—|•·".contains(text.ch(0))) {
        return true;
    }
    let c = text.ch(j);
    if "-–—".contains(c) {
        return j == 0 || chars::is_space(text.ch(j - 1));
    }
    if c == '.' {
        let word = Text::new(text.sub(j.saturating_sub(12), j));
        let wm = WORD_TAIL.find(&word, 0, word.len());
        return match wm {
            None => true,
            Some(wm) => {
                let g = word.slice(wm.start, wm.end);
                !(g.len() <= 3 && chars::all_alphabetic(g) || g.len() <= 2)
            }
        };
    }
    true
}

pub(crate) fn id_number_label(cues: &Cues, a: usize) -> Option<Cue> {
    let spans = cues.id_number_labels();
    if spans.is_empty() {
        return None;
    }
    let ends: Vec<usize> = spans.iter().map(|s| s.1).collect();
    let i = ends.partition_point(|&p| p <= a).checked_sub(1)?;
    let (s, end) = spans[i];
    if a - end > 40 || TIGHT.find_exact(&cues.folded, end, a).is_none() || cues.covers(s, end) {
        return None;
    }
    if ID_LABEL_OWNER.find(&cues.folded, 0, s).is_some() {
        return Some(Cue::new(s, end, Arc::from("NATIONAL_ID")));
    }
    let mut d = s;
    while let Some(found) = ID_LABEL_DET.find(&cues.folded, 0, d) {
        d = found.start;
    }
    if !opens_clause(&cues.folded, d) {
        return None;
    }
    Some(Cue::new(s, end, Arc::from("NATIONAL_ID")))
}
