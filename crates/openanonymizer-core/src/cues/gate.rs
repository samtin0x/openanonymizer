//! The prefix gate of a dispatch table: every match of the pattern for key character c starts with one of that
//! pattern's literal prefixes (or with c itself when no finite prefix set is known), so a start where no prefix
//! occurs cannot match. The check is exact, and it rejects most word starts before any regex runs.
use crate::matching::{match_prefixes, RuleSpec, PREFIX_LEN};
use crate::text::Text;
use aho_corasick::{AhoCorasick, AhoCorasickKind, Anchored, Input, MatchKind, StartKind};
use std::collections::HashMap;

/// One automaton over the literal prefixes of every pattern of a dispatch table.
#[derive(Debug)]
pub(super) struct PrefixGate(AhoCorasick);

impl PrefixGate {
    /// The gate of `pats` (key character -> pattern), or None when its automaton does not build.
    pub(super) fn build(pats: &HashMap<char, RuleSpec>) -> Option<PrefixGate> {
        let mut lits: Vec<Vec<u8>> = vec![];
        for (c, p) in pats {
            match match_prefixes(p, PREFIX_LEN) {
                Some(v) => lits.extend(v),
                None => lits.push(c.to_string().into_bytes()),
            }
        }
        AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .start_kind(StartKind::Both)
            .kind(Some(AhoCorasickKind::DFA))
            .build(&lits)
            .ok()
            .map(PrefixGate)
    }

    /// Every code point of `f` where some prefix starts, in order: one overlapping scan of the whole text.
    pub(super) fn starts(&self, f: &Text) -> Vec<usize> {
        let hay = f.as_str();
        let mut v: Vec<usize> = vec![];
        for m in self.0.find_overlapping_iter(Input::new(hay.as_bytes())) {
            if hay.is_char_boundary(m.start()) {
                v.push(f.char_index(m.start()));
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Whether some prefix starts at code point `i` of `f`.
    #[inline]
    pub(super) fn allows(&self, f: &Text, i: usize) -> bool {
        let hay = f.as_str().as_bytes();
        let input = Input::new(hay).span(f.byte(i)..hay.len()).anchored(Anchored::Yes);
        self.0.find(input).is_some()
    }
}
