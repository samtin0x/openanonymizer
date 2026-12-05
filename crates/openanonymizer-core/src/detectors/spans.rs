//! Overlap and cover queries over the spans of earlier findings, in logarithmic time.
//!
//! A finder that checks each candidate against every earlier finding does work proportional to the product of the
//! two counts, which a text dense with identifiers makes quadratic in its length. These indexes answer the same
//! questions with a binary search.
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

/// A fixed set of spans (`start..end`, code points), possibly overlapping.
#[derive(Debug, Default)]
pub(crate) struct SpanIndex {
    /// The spans, sorted by start.
    spans: Vec<(usize, usize)>,
    /// `max_end[i]`: the largest end among `spans[..=i]`.
    max_end: Vec<usize>,
}

impl SpanIndex {
    pub(crate) fn new(spans: impl IntoIterator<Item = (usize, usize)>) -> SpanIndex {
        let mut spans: Vec<(usize, usize)> = spans.into_iter().collect();
        spans.sort_unstable();
        SpanIndex::of_sorted(spans)
    }

    fn of_sorted(spans: Vec<(usize, usize)>) -> SpanIndex {
        let max_end = spans
            .iter()
            .scan(0, |m, &(_, e)| {
                *m = e.max(*m);
                Some(*m)
            })
            .collect();
        SpanIndex { spans, max_end }
    }

    /// Whether some span overlaps `a..b`: starts before `b` and ends after `a`.
    pub(crate) fn overlaps(&self, a: usize, b: usize) -> bool {
        let k = self.spans.partition_point(|&(s, _)| s < b);
        k > 0 && self.max_end[k - 1] > a
    }

    /// Whether some span covers `a..b`: starts at or before `a` and ends at or after `b`.
    pub(crate) fn covers(&self, a: usize, b: usize) -> bool {
        let k = self.spans.partition_point(|&(s, _)| s <= a);
        k > 0 && self.max_end[k - 1] >= b
    }
}

/// A fixed set of spans with overlap queries restricted to the spans at least as long as a given length (the
/// "overlaps a match that is not shorter" checks of the category finders). The index for each length is built on
/// its first query; a finder asks for a few lengths.
#[derive(Debug, Default)]
pub(crate) struct LengthIndex {
    all: SpanIndex,
    by_len: RefCell<HashMap<usize, SpanIndex>>,
}

impl LengthIndex {
    pub(crate) fn new(spans: impl IntoIterator<Item = (usize, usize)>) -> LengthIndex {
        LengthIndex { all: SpanIndex::new(spans), by_len: RefCell::default() }
    }

    /// Whether some span overlaps `a..b`.
    pub(crate) fn overlaps(&self, a: usize, b: usize) -> bool {
        self.all.overlaps(a, b)
    }

    /// Whether some span of at least `len` characters overlaps `a..b`.
    pub(crate) fn overlaps_at_least(&self, a: usize, b: usize, len: usize) -> bool {
        let mut by_len = self.by_len.borrow_mut();
        let idx = by_len.entry(len).or_insert_with(|| {
            SpanIndex::of_sorted(self.all.spans.iter().copied().filter(|&(s, e)| e - s >= len).collect())
        });
        idx.overlaps(a, b)
    }
}

/// A growing set of spans, possibly overlapping. A query looks only at the spans that start less than the longest
/// span's length before it, so it stays cheap while the spans are short (a finder's own values).
#[derive(Debug, Default)]
pub(crate) struct GrowingSpans {
    /// start -> the ends of the spans that start there
    by_start: BTreeMap<usize, Vec<usize>>,
    longest: usize,
}

impl GrowingSpans {
    pub(crate) fn insert(&mut self, a: usize, b: usize) {
        self.longest = self.longest.max(b - a);
        self.by_start.entry(a).or_default().push(b);
    }

    /// The spans that may overlap `a..b`.
    fn near(&self, a: usize, b: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let from = (a + 1).saturating_sub(self.longest).min(b);
        self.by_start.range(from..b).flat_map(|(&s, ends)| ends.iter().map(move |&e| (s, e)))
    }

    /// Whether some span overlaps `a..b`.
    pub(crate) fn overlaps(&self, a: usize, b: usize) -> bool {
        self.near(a, b).any(|(_, e)| e > a)
    }

    /// Whether some span of at least `len` characters overlaps `a..b`.
    pub(crate) fn overlaps_at_least(&self, a: usize, b: usize, len: usize) -> bool {
        self.near(a, b).any(|(s, e)| e > a && e - s >= len)
    }

    /// Whether some span contains position `p`.
    pub(crate) fn contains(&self, p: usize) -> bool {
        self.overlaps(p, p + 1)
    }
}

/// A growing set of disjoint spans: a span is added only where it overlaps none of those already in.
#[derive(Debug, Default)]
pub(crate) struct DisjointSpans {
    /// start -> end
    spans: BTreeMap<usize, usize>,
}

impl DisjointSpans {
    /// Whether some span overlaps `a..b`. The spans are disjoint, so the last one that starts before `b` ends last
    /// among those.
    pub(crate) fn overlaps(&self, a: usize, b: usize) -> bool {
        self.spans.range(..b).next_back().is_some_and(|(_, &e)| e > a)
    }

    /// Add `a..b`, which must overlap none of the spans already in.
    pub(crate) fn insert(&mut self, a: usize, b: usize) {
        debug_assert!(!self.overlaps(a, b), "{a}..{b} overlaps a span already in");
        self.spans.insert(a, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The linear scans the indexes replace.
    fn overlaps(spans: &[(usize, usize)], a: usize, b: usize) -> bool {
        spans.iter().any(|&(s, e)| s < b && e > a)
    }

    fn covers(spans: &[(usize, usize)], a: usize, b: usize) -> bool {
        spans.iter().any(|&(s, e)| s <= a && e >= b)
    }

    #[test]
    fn the_index_agrees_with_a_linear_scan() {
        let sets: [&[(usize, usize)]; 4] =
            [&[], &[(3, 5)], &[(0, 10), (2, 3), (12, 14)], &[(5, 9), (1, 4), (6, 7), (8, 15), (15, 16)]];
        for spans in sets {
            let idx = SpanIndex::new(spans.iter().copied());
            for a in 0..18 {
                for b in a..19 {
                    assert_eq!(idx.overlaps(a, b), overlaps(spans, a, b), "{spans:?} overlaps {a}..{b}");
                    assert_eq!(idx.covers(a, b), covers(spans, a, b), "{spans:?} covers {a}..{b}");
                }
            }
        }
    }

    #[test]
    fn length_and_growing_sets_agree_with_a_linear_scan() {
        let spans = [(5, 9), (1, 4), (6, 7), (8, 15), (15, 16), (3, 3), (20, 40)];
        let fixed = LengthIndex::new(spans.iter().copied());
        let mut growing = GrowingSpans::default();
        for &(a, b) in &spans {
            growing.insert(a, b);
        }
        for a in 0..44 {
            for b in a..45 {
                let want = overlaps(&spans, a, b);
                assert_eq!((fixed.overlaps(a, b), growing.overlaps(a, b)), (want, want), "{a}..{b}");
                for len in 0..25 {
                    let want = spans.iter().any(|&(s, e)| s < b && e > a && e - s >= len);
                    assert_eq!(fixed.overlaps_at_least(a, b, len), want, "{a}..{b} len {len}");
                    assert_eq!(growing.overlaps_at_least(a, b, len), want, "{a}..{b} len {len}");
                }
            }
            assert_eq!(growing.contains(a), spans.iter().any(|&(s, e)| s <= a && a < e), "{a}");
        }
    }

    #[test]
    fn disjoint_spans_agree_with_a_linear_scan() {
        let mut set = DisjointSpans::default();
        let mut plain = vec![];
        for (a, b) in [(10, 12), (2, 5), (20, 30), (5, 6), (12, 13)] {
            assert!(!set.overlaps(a, b));
            set.insert(a, b);
            plain.push((a, b));
        }
        for a in 0..32 {
            for b in a..33 {
                assert_eq!(set.overlaps(a, b), overlaps(&plain, a, b), "{a}..{b}");
            }
        }
    }
}
