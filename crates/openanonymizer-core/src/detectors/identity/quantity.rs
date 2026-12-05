//! Numbers that are not identifiers: counts and quantities, round numbers, names after a number, timestamps.

use crate::cues::{Cues, NEG};
use crate::detectors::identity::LazyRx;
use crate::text::chars::{self, is_digit};
use crate::text::Text;
use crate::{rule, rx};

static COUNT_AFTER: LazyRx = rule!("identity.count_after");
static ROUND3: LazyRx = rule!("identity.round3");
static THOUSANDS_GROUPS: LazyRx = rule!("identity.thousands_groups");
static NEG_GAP: LazyRx = rule!("identity.neg_gap");
static TS: LazyRx = rule!("identity.ts");
static LOG_TS: LazyRx = rule!("identity.log_ts");

static SEP_ROUND: LazyRx = rx!(r"[ .,'\x{a0}\x{202f}]");

pub(crate) fn quantity_after(f: &Text, b: usize) -> bool {
    COUNT_AFTER.find_anchored(f, b, f.len()).is_some()
}

pub(crate) fn round_count(seg: &str) -> bool {
    let compact = SEP_ROUND.replace_all(seg, "");
    if !chars::all_digits(compact.chars()) || !ROUND3.is_full_match(&compact) {
        return false;
    }
    compact == seg || THOUSANDS_GROUPS.is_full_match(seg)
}

pub(crate) fn named_after(text: &Text, cues: &Cues, b: usize) -> bool {
    match cues.after(b, 12) {
        Some(c) => c.is(NEG) && NEG_GAP.find_exact(text, b, c.start).is_some(),
        None => false,
    }
}

pub(crate) fn timestamp(text: &Text, a: usize, b: usize) -> bool {
    if a > 1 && text.ch(a - 1) == ':' && is_digit(text.ch(a - 2)) {
        return true;
    }
    let seg = Text::new(text.sub(a, b));
    TS.find_anchored(&seg, 0, seg.len()).is_some()
        || (a > 0 && text.ch(a - 1) == '[' && LOG_TS.find_anchored(&seg, 0, seg.len()).is_some())
}
