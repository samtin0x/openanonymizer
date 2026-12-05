//! Lists of values after one cue ("IDs 1234567, 2345678 and 3456789").

use crate::cues::Cues;
use crate::detectors::identity::contextual::shape::not_a_value;
use crate::detectors::identity::quantity::timestamp;
use crate::detectors::identity::registry;
use crate::detectors::identity::{strip_separators, LazyRx, DATE, DOC_KINDS, DOC_TOKEN, UUID};
use crate::detectors::{Match, Reason};
use crate::rule;
use crate::text::chars::{count_digits, is_alphanumeric};
use crate::text::Text;
use openanonymizer_stdnum::custom as validators;

static LIST_GAP: LazyRx = rule!("contextual.list_gap");

fn list_ok(text: &Text, a: usize, b: usize) -> bool {
    let seg = text.slice(a, b);
    let digits = count_digits(seg);
    let al = seg.iter().filter(|&&c| is_alphanumeric(c)).count();
    (8..=13).contains(&al) && digits >= 6 || DOC_TOKEN.is_full_match(text.sub(a, b))
}

pub(crate) fn extend_lists(
    text: &Text,
    cues: &Cues,
    found: &[Match],
    cand: &[(usize, usize)],
    taken: &[Match],
) -> Vec<Match> {
    let mut out = vec![];
    let starts: Vec<usize> = cand.iter().map(|c| c.0).collect();
    let mut busy: Vec<(usize, usize)> =
        taken.iter().map(|t| (t.start, t.end)).chain(found.iter().map(|m| (m.start, m.end))).collect();
    for m in found {
        if !DOC_KINDS.contains(&m.kind) && !registry::TYPES.contains(&m.kind) {
            continue;
        }
        let (mut end, mut n) = (m.end, 0);
        while n < 3 {
            let i = starts.partition_point(|&p| p < end);
            if i >= cand.len() {
                break;
            }
            let (a, b) = cand[i];
            if a - end > 25 || LIST_GAP.find_exact(&cues.folded, end, a).is_none() || a == end || cues.covers(end, a) {
                break;
            }
            if busy.iter().any(|&(x, y)| x < b && a < y) {
                end = b;
                n += 1;
                continue;
            }
            let seg = text.sub(a, b);
            if !list_ok(text, a, b)
                || DATE.is_full_match(seg)
                || timestamp(text, a, b)
                || UUID.is_full_match(seg)
                || not_a_value(text, cues, &m.kind, a, b, seg)
            {
                break;
            }
            out.push(Match::new(
                a,
                b,
                m.kind.clone(),
                (validators::deleet(&strip_separators(seg))).to_uppercase(),
                Reason::Context,
            ));
            busy.push((a, b));
            end = b;
            n += 1;
        }
    }
    out
}
