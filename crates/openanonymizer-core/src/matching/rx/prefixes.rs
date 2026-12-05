//! The literal prefixes every match of a rule starts with, and the gate built from them.

use super::super::spec::RuleSpec;
use super::compile::{flag, parse_hir, scan_groups};
use crate::text::Text;

/// The literal prefixes of a rule, as one automaton: a start where none of them begins cannot start a match.
pub(super) struct PrefixGate {
    ac: aho_corasick::AhoCorasick,
    /// The longest prefix, in bytes.
    longest: usize,
}

impl PrefixGate {
    /// The gate of `spec`'s regex, or None when it has no finite prefix set or the automaton does not build.
    pub(super) fn of(spec: &RuleSpec) -> Option<PrefixGate> {
        use aho_corasick::{AhoCorasick, AhoCorasickKind, MatchKind};
        // a word list has hundreds of alternatives: more literals than the default extraction keeps
        let lits = literal_prefixes(spec, 8, Some(4096))?;
        let longest = lits.iter().map(Vec::len).max().unwrap_or(0);
        // a DFA is fastest, but a few thousand prefixes would make it megabytes per rule
        let kind = if lits.len() <= 256 { AhoCorasickKind::DFA } else { AhoCorasickKind::ContiguousNFA };
        let ac = AhoCorasick::builder().match_kind(MatchKind::Standard).kind(Some(kind)).build(&lits).ok()?;
        Some(PrefixGate { ac, longest })
    }

    /// Every code point in `pos..end` of `t` where some prefix begins (and ends by `end`), in order, from one
    /// overlapping scan that only reads as far as the caller consumes: a search that stops at its first match does
    /// not pay for the rest of the text.
    pub(super) fn starts<'t>(&'t self, t: &'t Text, pos: usize, end: usize) -> impl Iterator<Item = usize> + 't {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let hay = &t.as_str().as_bytes()[..t.byte(end)];
        let input = aho_corasick::Input::new(hay).span(t.byte(pos)..hay.len());
        let mut found = self.ac.find_overlapping_iter(input);
        // overlapping matches come in order of their end, so a start is final once the scan has passed it by the
        // longest prefix: no later match can start before it
        let mut pending: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
        let mut scanned_to = 0;
        let mut done = false;
        let mut last = None;
        std::iter::from_fn(move || loop {
            if let Some(&Reverse(s)) = pending.peek() {
                if done || s + self.longest <= scanned_to {
                    pending.pop();
                    if last == Some(s) {
                        continue;
                    }
                    last = Some(s);
                    return Some(t.char_index(s));
                }
            }
            if done {
                return None;
            }
            match found.next() {
                Some(m) => {
                    scanned_to = m.end();
                    pending.push(Reverse(m.start()));
                }
                None => done = true,
            }
        })
    }
}

/// The longest literal prefix, in bytes, that the prefix gates of the word lists and the cue dispatch look for.
pub const PREFIX_LEN: usize = 8;

/// Byte prefixes (at most `max_len` bytes each) such that every match of `spec` starts with one of them
/// (regex-syntax's prefix extraction on the rule's regex, or on the prefilter of a backtracking rule). None: no
/// finite set is known (a backreference has no exact lookaround-free superset).
#[must_use]
pub fn match_prefixes(spec: &RuleSpec, max_len: usize) -> Option<Vec<Vec<u8>>> {
    literal_prefixes(spec, max_len, None)
}

/// [`match_prefixes`], extracting up to `max_total` literals of at most `max_len` bytes when given (regex-syntax's
/// default limits otherwise).
pub(super) fn literal_prefixes(spec: &RuleSpec, max_len: usize, max_total: Option<usize>) -> Option<Vec<Vec<u8>>> {
    use regex_syntax::hir::literal::{ExtractKind, Extractor};
    if spec.never {
        return Some(vec![]);
    }
    if !spec.any_of.is_empty() {
        let mut out = vec![];
        for b in &spec.any_of {
            out.extend(literal_prefixes(b, max_len, max_total)?);
        }
        out.sort();
        out.dedup();
        return Some(out);
    }
    let source = match (&spec.regex, &spec.backtrack) {
        (Some(r), _) => r,
        (None, Some(bt)) if !scan_groups(bt).1 => spec.prefilter.as_ref()?,
        _ => return None,
    };
    let hir = parse_hir(&format!("{}{source}", flag(spec.ignore_case))).ok()?;
    let mut ex = Extractor::new();
    ex.kind(ExtractKind::Prefix);
    if let Some(n) = max_total {
        ex.limit_total(n).limit_literal_len(max_len);
    }
    let seq = ex.extract(&hir);
    let lits = seq.literals()?;
    let mut out: Vec<Vec<u8>> = vec![];
    for l in lits {
        let b = l.as_bytes();
        if b.is_empty() {
            return None;
        }
        out.push(b[..b.len().min(max_len)].to_vec());
    }
    out.sort();
    out.dedup();
    Some(out)
}
