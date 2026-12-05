//! The rule format: one pattern in Rust regex syntax, plus the checks the regex engine cannot express.
//!
//! A rule's `regex` runs on the regex-automata meta engine (leftmost-first, so it reports the match a backtracking
//! engine would). Lookarounds are not regex syntax there; a rule states them as checks instead:
//!
//! - `before`: a fixed-width lookbehind at a fixed offset from the match start;
//! - `at_start`: a lookahead at a fixed offset from the match start;
//! - `followed_by`: text that must follow the match; it is matched with the rule, but the reported match ends
//!   where `regex` ends (a lookahead the regex engine can consume);
//! - `after`: a lookahead on the match end that the engine cannot consume (a negative one longer than one
//!   character, or one with lookarounds of its own). When it fails, the call falls back to `backtrack`, a
//!   backtracking engine anchored at that start, which tries the remaining candidates in order.
//!
//! Patterns with lookarounds or backreferences inside them have no `regex`: they run on `backtrack` alone, at the
//! starts where `prefilter` (the pattern with its lookarounds removed, a superset) matches.
//!
//! An alternation whose branches carry lookarounds of their own (`(?<!x)(?:words)(?!x)|(?:other words)`) can
//! instead be written as `any_of`, one rule per branch in order: each branch keeps its checks on the regex engine.
//!
//! The regex classes follow the engine's character model: `[\p{L}\p{N}_]` for word characters,
//! `[\s\x1c-\x1f]` for whitespace, `\d` for Unicode decimal digits.
use serde::Deserialize;

/// One pattern of the rule files.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RuleSpec {
    /// The pattern, in Rust regex syntax without lookarounds. None: the rule runs on `backtrack` alone.
    pub regex: Option<String>,
    /// Case-insensitive matching (for `regex`, `followed_by`, `backtrack`, `prefilter` and the start checks).
    pub ignore_case: bool,
    /// Lookbehinds on the match start.
    pub before: Vec<Before>,
    /// Lookaheads at a fixed offset from the match start.
    pub at_start: Vec<AtStart>,
    /// What must follow the match (consumed, not reported).
    pub followed_by: Option<String>,
    /// Lookaheads on the match end, with `backtrack` as the fallback when one fails.
    pub after: Vec<After>,
    /// The whole pattern for a backtracking engine (fancy-regex syntax: Rust syntax plus lookarounds and
    /// backreferences).
    pub backtrack: Option<String>,
    /// A lookaround-free superset of `backtrack`: the backtracking engine only runs where this matches.
    pub prefilter: Option<String>,
    /// Search by an anchored match at each start whose character is in this class (and whose start checks
    /// hold), instead of one unanchored search: for long counted repetitions behind a lookbehind, and for large
    /// word lists with Unicode word classes, whose unanchored lazy DFA outgrows its cache. When every match
    /// starts with one of a finite set of literals, only the starts where one begins are tried (one literal
    /// scan finds them).
    pub scan_starts: Option<String>,
    /// The pattern never matches.
    pub never: bool,
    /// An ordered alternation of rules, each with its own checks: the leftmost match of any of them, and of matches
    /// at the same start the one of the earliest rule, which is what a backtracking engine reports for `A|B`. The
    /// groups of a match are those of the branch that matched. A rule with branches has no other field.
    pub any_of: Vec<RuleSpec>,
}

/// A lookbehind on the match start: the `width` characters that end `at` characters after the start match
/// `regex` (fully), or must not when `negate` is set.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Before {
    /// Offset from the match start of the position the lookbehind looks back from.
    pub at: usize,
    /// Characters it looks at (a lookbehind is fixed width).
    pub width: usize,
    /// The lookbehind must not match.
    pub negate: bool,
    /// The text it looks at, in Rust regex syntax without lookarounds.
    pub regex: String,
}

/// A lookahead `at` characters after the match start.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AtStart {
    /// Offset from the match start.
    pub at: usize,
    /// The lookahead must not match.
    pub negate: bool,
    /// What it matches (anchored at its position).
    pub rule: RuleSpec,
}

/// A lookahead on the match end.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct After {
    /// The lookahead must not match.
    pub negate: bool,
    /// What it matches (anchored at the match end).
    pub rule: RuleSpec,
}

impl RuleSpec {
    /// A rule that is just `regex`.
    #[must_use]
    pub fn regex(regex: &str) -> RuleSpec {
        RuleSpec { regex: Some(regex.to_owned()), ..RuleSpec::default() }
    }

    /// The same rule, matched case-insensitively.
    #[must_use]
    pub fn ignore_case(mut self) -> RuleSpec {
        self.ignore_case = true;
        self
    }

    /// The same rule, followed by `regex` (consumed, not reported).
    #[must_use]
    pub fn followed_by(mut self, regex: &str) -> RuleSpec {
        self.followed_by = Some(regex.to_owned());
        self
    }
}
