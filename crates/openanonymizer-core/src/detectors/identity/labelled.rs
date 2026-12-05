//! A labelled personal-ID value that no checksum path took (`ID_UNVERIFIED`).
use crate::cues::{Cue, Cues};
use crate::detectors::Detector;
use crate::detectors::{DisjointSpans, Match, Reason, SpanIndex};
use crate::matching::Rx;
use crate::rules;
use crate::text::chars::{self, is_digit};
use crate::text::views::not_grouped;
use crate::text::Text;
use crate::{rule, rx};
use std::collections::HashSet;
use std::sync::LazyLock;

static NOT_ID: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("labelled.not_id"));
static AMBIGUOUS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("labelled.ambiguous"));
static VALUE: LazyLock<Rx> = rule!("labelled.value");
static GROUP: LazyLock<Rx> = rule!("labelled.group");
static UNIT: LazyLock<Rx> = rule!("labelled.unit");
static GAP_STOP: LazyLock<Rx> = rule!("labelled.gap_stop");
static TIGHT: LazyLock<Rx> = rule!("labelled.tight");
static MARK: LazyLock<Rx> = rule!("labelled.mark");
static COUNTER: LazyLock<Rx> = rule!("labelled.counter");
static STAMP: LazyLock<Rx> = rule!("labelled.stamp");
static NON_WORD: LazyLock<Rx> = rx!(r"[^\p{L}\p{N}_]");
static TIME: LazyLock<Rx> = rx!(r"\d{1,2}[.:]\d{2}(?:[.:]\d{2})?");

fn bound(text: &Text, cues: &Cues, cue_start: usize, cue_end: usize, a: usize) -> bool {
    let gap = text.sub(cue_end, a);
    let gt = Text::new(gap);
    let word = NON_WORD.replace_all(cues.folded.sub(cue_start, cue_end), "");
    let wl = word.chars().count();
    if AMBIGUOUS.contains(&word) || (wl <= 2 && chars::all_alphabetic(word.chars())) {
        return MARK.find(&gt, 0, gt.len()).is_some() && gt.len() <= 25;
    }
    if TIGHT.find_exact(&gt, 0, gt.len()).is_some() {
        return true;
    }
    let g = gap.trim_end_matches(|c| " \t'\"«»„“”".contains(c));
    if (g.ends_with(':') || g.ends_with('=')) && gt.len() <= 40 {
        return true;
    }
    let w = gap.trim_matches(|c| " \t:=,'\"".contains(c));
    let wn = w.chars().count();
    wl > 3 && 0 < wn && wn <= 14 && !w.contains(' ') && !w.chars().any(is_digit)
}

/// The values with the shape of a personal identifier right after a personal-ID label, outside `taken`.
pub fn unverified_ids(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    if cues.items.is_empty() || text.chars().iter().filter(|&&c| is_digit(c)).count() < 5 {
        return vec![];
    }
    let taken = SpanIndex::new(taken.iter().map(|t| (t.start, t.end)));
    let mut kept = DisjointSpans::default();
    let mut out: Vec<Match> = vec![];
    for cue in &cues.items {
        if NOT_ID.contains(&*cue.kind) {
            continue;
        }
        let Some((a, b)) = labelled_value(text, cues, cue) else { continue };
        if !has_id_shape(text, a, b) || taken.overlaps(a, b) || kept.overlaps(a, b) {
            continue;
        }
        let seg = Text::new(text.sub(a, b));
        if text.sub(a, b).contains(':') || TIME.find_exact(&seg, 0, seg.len()).is_some() {
            continue;
        }
        kept.insert(a, b);
        out.push(Match::new(a, b, "ID_UNVERIFIED", text.sub(a, b), Reason::Context));
    }
    out
}

/// The span of the first value with a digit after `cue`, from its first group with a digit to its last group with
/// a digit (or a final capital), when the cue is the nearest one before it and binds it.
fn labelled_value(text: &Text, cues: &Cues, cue: &Cue) -> Option<(usize, usize)> {
    let (cue_start, cue_end) = (cue.start, cue.end);
    let m = VALUE
        .find_all(text, cue_end, (cue_end + 70).min(text.len()))
        .into_iter()
        .find(|v| text.slice(v.start, v.end).iter().any(|&c| is_digit(c)))?;
    if m.start - cue_end > 45 || GAP_STOP.find(text, cue_end, m.start).is_some() {
        return None;
    }
    let nearest = cues.before(m.start, 45)?;
    if nearest.start != cue_start || nearest.end != cue_end {
        return None;
    }
    let sub = Text::new(m.as_str(text));
    let mut groups: Vec<(usize, usize)> =
        GROUP.find_all(&sub, 0, sub.len()).iter().map(|g| (g.start + m.start, g.end + m.start)).collect();
    let has_digit = |x: (usize, usize)| text.slice(x.0, x.1).iter().any(|&c| is_digit(c));
    let first = groups.iter().position(|&g| has_digit(g))?;
    groups.drain(..first);
    while let Some(&last) = groups.last() {
        if !has_digit(last) && !(last.1 - last.0 == 1 && chars::is_upper(text.ch(last.0))) {
            groups.pop();
        } else {
            break;
        }
    }
    let (a, b) = (groups.first()?.0, groups.last()?.1);
    bound(text, cues, cue_start, cue_end, a).then_some((a, b))
}

/// Whether `a..b` has the length and digit count of an identifier and is not an IPv4 address or a date, a
/// quantity, a counter, a round or repetitive number or a date stamp.
fn has_id_shape(text: &Text, a: usize, b: usize) -> bool {
    let val: String = text.slice(a, b).iter().filter(|c| c.is_ascii_alphanumeric()).collect();
    let vc: Vec<char> = val.chars().collect();
    let digits = vc.iter().filter(|&&c| is_digit(c)).count();
    let all_digits = chars::all_digits(&vc);
    if !(6..=20).contains(&vc.len()) || digits < 5 || vc.len() - digits > 5 || (all_digits && digits < 8) {
        return false;
    }
    if not_grouped(text, a)
        || UNIT.find_anchored(text, b, text.len()).is_some()
        || COUNTER.find_anchored(text, b, text.len()).is_some()
    {
        return false;
    }
    if all_digits {
        let distinct: HashSet<char> = vc.iter().copied().collect();
        if val.ends_with("0000") || distinct.len() <= 2 {
            return false;
        }
    }
    let nospace = text.sub(a, b).replace(' ', "");
    let ns = Text::new(&nospace);
    let vt = Text::new(&val);
    STAMP.find_exact(&ns, 0, ns.len()).is_none() && STAMP.find_exact(&vt, 0, vt.len()).is_none()
}

/// Labelled personal-ID values that no checksum path took ([`unverified_ids`]).
#[derive(Debug)]
pub struct Labelled;

impl Detector for Labelled {
    fn name(&self) -> &'static str {
        "labelled"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        unverified_ids(text, cues, taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(s: &str) -> Vec<(usize, usize, String)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        unverified_ids(&t, &cues, &[]).into_iter().map(|m| (m.start, m.end, m.value)).collect()
    }

    #[test]
    fn a_labelled_id_value_is_reported() {
        assert_eq!(find("ID number 8372 9104 7731"), [(10, 24, "8372 9104 7731".to_owned())]);
        assert_eq!(find("ID number: 8372-9104-7731"), [(11, 25, "8372-9104-7731".to_owned())]);
        assert_eq!(find("patient ID: 7734-21-9908"), [(12, 24, "7734-21-9908".to_owned())]);
        assert_eq!(find("ID number ab3829174").len(), 1, "letters and digits");
    }

    #[test]
    fn no_cue_no_finding() {
        assert!(find("order 8372 9104 7731").is_empty());
        assert!(find("8372 9104 7731").is_empty());
    }

    #[test]
    fn value_shape_vetoes() {
        for s in [
            "ID number 8372910",           // all digits, fewer than 8
            "ID number 2024-05-17",        // a date
            "ID number 20240517",          // a date stamp
            "ID number 12:30",             // a time
            "ID number 83729100000",       // a round number
            "ID number 1212121212",        // two distinct digits
            "ID number 8372 9104 7731 kg", // a quantity
        ] {
            assert!(find(s).is_empty(), "{s:?}: {:?}", find(s));
        }
    }

    #[test]
    fn the_value_must_follow_its_label_closely() {
        let far = format!("ID number{}8372 9104 7731", " ".repeat(50));
        assert!(find(&far).is_empty());
    }

    #[test]
    fn a_span_already_taken_is_skipped() {
        let s = "ID number 8372 9104 7731";
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        let taken = [Match::new(15, 19, "X", "", Reason::Checksum)];
        assert!(unverified_ids(&t, &cues, &taken).is_empty(), "any overlap blocks it");
    }
}
