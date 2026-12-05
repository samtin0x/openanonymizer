//! Overlap resolution: the longest match wins.
use crate::detectors::Match;
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Longest match wins; ties go to the more reliable evidence, then to the earlier start.
#[must_use]
pub(super) fn resolve(mut ms: Vec<Match>) -> Vec<Match> {
    // stable sort: equal keys keep their input order
    ms.sort_by_key(|m| (Reverse(m.end.saturating_sub(m.start)), Reverse(m.reason.priority()), m.start));
    // accepted spans, start -> end; they never overlap, so only the last one starting before a candidate's end
    // can overlap it
    let mut taken: BTreeMap<usize, usize> = BTreeMap::new();
    let mut out: Vec<Match> = vec![];
    for m in ms {
        if m.end > m.start && taken.range(..m.end).next_back().is_none_or(|(_, &e)| e <= m.start) {
            taken.insert(m.start, m.end);
            out.push(m);
        }
    }
    out.sort_by_key(|m| m.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::Reason;
    use crate::engine::tests::{m, spans};

    #[test]
    fn resolve_keeps_longest_then_most_reliable() {
        let got = resolve(vec![
            m(0, 4, Reason::Context),
            m(2, 10, Reason::Context),  // longest: wins over both neighbours
            m(10, 14, Reason::Context), // touches, does not overlap
            m(10, 14, Reason::Checksum),
            m(20, 20, Reason::Checksum), // empty: dropped
            m(30, 33, Reason::Pattern),
            m(31, 34, Reason::Structured), // same length, higher priority
        ]);
        let spans: Vec<(usize, usize, Reason)> = got.iter().map(|m| (m.start, m.end, m.reason)).collect();
        assert_eq!(spans, [(2, 10, Reason::Context), (10, 14, Reason::Checksum), (31, 34, Reason::Structured)]);
    }

    #[test]
    fn resolve_breaks_full_ties_by_the_earlier_start() {
        let got = resolve(vec![m(5, 9, Reason::Checksum), m(3, 7, Reason::Checksum)]);
        assert_eq!((got.len(), got[0].start), (1, 3));
    }

    #[test]
    fn resolve_keeps_the_first_of_identical_spans() {
        let a = Match::new(0, 4, "A", "v", Reason::Checksum);
        let b = Match::new(0, 4, "B", "v", Reason::Checksum);
        assert_eq!(resolve(vec![a.clone(), b.clone()]), std::slice::from_ref(&a));
        assert_eq!(resolve(vec![b.clone(), a]), [b], "the sort is stable: input order decides");
    }

    #[test]
    fn resolve_drops_a_span_contained_in_a_longer_one() {
        let got = resolve(vec![m(4, 6, Reason::Structured), m(0, 10, Reason::Context), m(9, 12, Reason::Pattern)]);
        assert_eq!(spans(&got), [(0, 10, "T")]);
    }

    #[test]
    fn resolve_output_is_sorted_and_disjoint() {
        let input: Vec<Match> = (0..40).map(|i| m((i * 7) % 50, (i * 7) % 50 + 1 + i % 6, Reason::Shape)).collect();
        let got = resolve(input);
        assert!(!got.is_empty());
        for w in got.windows(2) {
            assert!(w[0].end <= w[1].start, "{:?} overlaps {:?}", w[0], w[1]);
        }
        assert_eq!(resolve(got.clone()), got, "resolve is idempotent");
    }

    #[test]
    fn resolve_of_nothing_is_nothing() {
        assert!(resolve(vec![]).is_empty());
        assert!(resolve(vec![m(3, 3, Reason::Checksum), m(5, 2, Reason::Checksum)]).is_empty());
    }
}
