//! A word list split into two rules: `A`, its word-bounded Latin, Cyrillic and Greek words (a lookbehind and a
//! lookahead on the regex engine), and `B`, its words of the scripts without spaces (plain literals). As one
//! pattern `A|B` the lookarounds sit inside the first alternative, which leaves the whole pattern to the
//! backtracking engine; as two rules both run on the regex engine.
//!
//! The first characters of `A` and `B` are disjoint, so a match of `A|B` is a match of `A`, or a match of `B` that
//! does not start inside a match of `A` (where a word class of `A`, such as `letzte\w*`, ran on into it).

use super::{Rx, RxMatch};
use crate::text::Text;

/// The two rules of a split word list.
#[derive(Debug)]
pub struct Split {
    first: Rx,
    second: Rx,
}

impl Split {
    /// The split list of the rules `first` (the word-bounded words) and `second` (the other scripts' words).
    ///
    /// # Panics
    ///
    /// If either rule does not exist or does not compile.
    #[must_use]
    pub fn of_rules(first: &str, second: &str) -> Split {
        Split { first: crate::rules::compile(first), second: crate::rules::compile(second) }
    }

    /// Every match of `A|B` in `pos..end`, left to right.
    pub fn find_all(&self, t: &Text, pos: usize, end: usize) -> Vec<RxMatch> {
        let mut out = self.first.find_all(t, pos, end);
        let words = self.second.find_all(t, pos, end);
        if words.is_empty() {
            return out;
        }
        let n = out.len();
        for m in words {
            if !out[..n].iter().any(|a| a.start <= m.start && m.start < a.end) {
                out.push(m);
            }
        }
        out.sort_by_key(|m| m.start);
        out
    }

    /// The leftmost match of `A|B` in `pos..end`.
    pub fn find(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        self.find_all(t, pos, end).into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split() -> Split {
        Split {
            first: Rx::from_spec(&crate::matching::RuleSpec {
                before: vec![crate::matching::spec::Before {
                    at: 0,
                    width: 1,
                    negate: true,
                    regex: r"[^[^\p{L}\p{N}_]\p{Nd}_]".into(),
                }],
                ..crate::matching::RuleSpec::regex(r"(?:card|debit[\p{L}\p{N}_]*)")
                    .followed_by(r"(?:[[^\p{L}\p{N}_]\p{Nd}_]|\z)")
            }),
            second: Rx::new("カード|כרטיס"),
        }
    }

    fn spans(s: &str) -> Vec<(usize, usize)> {
        let t = Text::new(s);
        split().find_all(&t, 0, t.len()).iter().map(|m| (m.start, m.end)).collect()
    }

    #[test]
    fn the_matches_of_both_rules_in_order() {
        assert_eq!(spans("カード card כרטיס"), [(0, 3), (4, 8), (9, 14)]);
        assert_eq!(spans("scard card"), [(6, 10)], "word-bounded");
    }

    #[test]
    fn a_word_class_of_the_first_rule_takes_in_the_second_rules_word() {
        assert_eq!(spans("debitכרטיס ok"), [(0, 10)]);
        let t = Text::new("x debitכרטיס");
        assert_eq!(split().find(&t, 0, t.len()).map(|m| m.start), Some(2));
    }
}
