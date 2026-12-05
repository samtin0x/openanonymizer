//! A compiled rule ([`Rx`]): its regex on the regex-automata meta engine, the checks of its lookarounds in code,
//! the fast paths that skip the regex engine, and the backtracking fallback.
//!
//! All offsets in and out are code points (`Text`). `end` hides the text after it; text before `pos` stays
//! visible to lookbehinds and `\b`.

use super::cache::Regex;
use super::charset::CharSet;
use crate::text::Text;
use prefixes::PrefixGate;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

mod compile;
mod prefixes;
mod search;
#[cfg(test)]
mod tests;

pub use prefixes::{match_prefixes, PREFIX_LEN};

/// The capture group that holds the reported match when a rule consumes what follows it.
const BODY: &str = "__b";

/// A compiled rule.
pub struct Rx {
    /// The rule's regex (or its backtracking pattern when it has none), for diagnostics and timings.
    pub pattern: String,
    /// A lower bound on the longest run of `\d` in any match: a text with a shorter run cannot match. Applied to
    /// searches when >= 2.
    min_digit_run: usize,
    simple: Option<Simple>,
    starts: StartChecks,
    fast: Option<Fast>,
    backtrack: Option<Backtrack>,
    /// The rule's capturing groups (group 0 excluded).
    ngroups: usize,
    /// None when no group is named (no reference count to bump per match).
    group_names: Option<Arc<GroupNames>>,
    /// The branches of an ordered alternation (`any_of`); empty for every other rule.
    branches: Vec<Rx>,
}

/// A rule whose match is computed directly on the code points.
#[derive(Debug)]
enum Simple {
    /// `C{min,}`, greedy.
    Run { set: CharSet, min: usize },
    /// A fixed sequence of single characters (anchored and exact matches only).
    Seq(Vec<CharSet>),
}

/// The checks on a match start: lookbehinds and lookaheads at fixed offsets.
#[derive(Default)]
struct StartChecks {
    before: Vec<Before>,
    ahead: Vec<Ahead>,
}

struct Before {
    at: usize,
    width: usize,
    negate: bool,
    rx: Box<Rx>,
    /// Width-1 lookbehinds over a lookaround-free class: the verdict for every ASCII character.
    ascii: Option<[bool; 128]>,
}

/// A lookahead checked at a position (`at` after the match start, or the match end).
struct Ahead {
    at: usize,
    negate: bool,
    rx: Box<Rx>,
}

/// What a rule consumes after its reported match.
enum Tail {
    None,
    /// Exactly one character of a class, or (`or_end`) also the end of the text.
    OneChar {
        or_end: bool,
    },
    /// Any text: the match end comes from the capture group, and a full match checks it at the end.
    General {
        check: Box<Regex>,
    },
}

struct Fast {
    re: Regex,
    /// `(?:regex)\z`; None: a full match can never satisfy the tail.
    full: Option<Regex>,
    tail: Tail,
    /// Search by an anchored match at each start in this set whose start checks hold.
    scan_first: Option<CharSet>,
    /// With `scan_first`: the literal prefixes every match starts with; only the starts where one begins are
    /// tried (None: no finite set is known, every start in `scan_first` is tried).
    scan_gate: Option<PrefixGate>,
    /// Lookaheads on the match end; when one fails, the call falls back to the backtracking engine.
    after: Vec<Ahead>,
}

struct Backtrack {
    src: String,
    /// Anchored matches check the prefilter first (off where the caller has already filtered the starts).
    gate_anchored: bool,
    // compiled on first use (most rules only ever need one of them)
    search: OnceLock<fancy_regex::Regex>,
    anchored: OnceLock<fancy_regex::Regex>,
    full: OnceLock<fancy_regex::Regex>,
    /// A superset of the pattern that finds where it can match (an engine of it that does not build is skipped).
    pre: Option<Regex>,
}

struct GroupNames {
    /// group name -> group index
    names: HashMap<String, usize>,
    /// the name of group 1..n (None: unnamed)
    list: Vec<Option<String>>,
}

impl std::fmt::Debug for GroupNames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.list.fmt(f)
    }
}

impl std::fmt::Debug for Rx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rx").field("pattern", &self.pattern).field("engine", &self.engine()).finish_non_exhaustive()
    }
}

/// A match: its span and its groups, in code points.
#[derive(Clone, Debug)]
pub struct RxMatch {
    pub start: usize,
    pub end: usize,
    /// group 1..n at index 0..n-1
    groups: Vec<Option<(usize, usize)>>,
    group_names: Option<Arc<GroupNames>>,
}

impl RxMatch {
    /// A match without groups.
    #[inline]
    pub(super) fn plain(start: usize, end: usize) -> RxMatch {
        RxMatch { start, end, groups: vec![], group_names: None }
    }

    /// The span of group `i` (0: the whole match).
    #[must_use]
    pub fn group(&self, i: usize) -> Option<(usize, usize)> {
        if i == 0 {
            Some((self.start, self.end))
        } else {
            self.groups.get(i - 1).copied().flatten()
        }
    }

    /// The span of the group called `name`.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<(usize, usize)> {
        self.group_names.as_ref()?.names.get(name).and_then(|&i| self.group(i))
    }

    /// For an alternation of named groups: the matched named group that closed last.
    #[must_use]
    pub fn last_named_group(&self) -> Option<&str> {
        let group_names = self.group_names.as_ref()?;
        let mut best: Option<(usize, usize, usize)> = None; // (end, -start, idx)
        for (k, g) in self.groups.iter().enumerate() {
            if let (Some((s, e)), Some(Some(_))) = (g, group_names.list.get(k)) {
                let key = (*e, usize::MAX - *s, k);
                if best.is_none_or(|b| key > b) {
                    best = Some(key);
                }
            }
        }
        best.and_then(|(_, _, k)| group_names.list[k].as_deref())
    }

    /// The matched text.
    pub fn as_str<'t>(&self, t: &'t Text) -> &'t str {
        t.sub(self.start, self.end)
    }
}
