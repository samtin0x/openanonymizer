//! Word lists matched on the folded text: one alternation of words, bounded by letters where the script separates
//! words with spaces.
//!
//! A lexicon has two parts, tried in this order at each position:
//!
//! - `bounded` words match whole words: no letter right before or after (a trailing `[\p{L}\p{N}_]*` in a word
//!   takes case endings);
//! - `unbounded` words, of scripts written without spaces (Hebrew, Arabic, Indic, Thai, CJK), match anywhere: they
//!   take prefixes and are not separated from their neighbours.
//!
//! Within a part the words are tried in their listed order, as a backtracking alternation does. A word may carry a
//! lookaround of its own (`(?<!\d )min`): the consecutive words of that kind run on the backtracking engine as one
//! rule, the others on the regex engine, so most of a lexicon never backtracks.
//!
//! A rule of hundreds of words with Unicode word endings makes an unanchored search slow (its lazy DFA keeps
//! building states), so a rule is only tried, anchored, where one of its literal prefixes starts: every match
//! starts with one, so the result is the same.
use super::spec::Before;
use super::{match_prefixes, RuleSpec, Rx, RxMatch, PREFIX_LEN};
use crate::text::Text;
use aho_corasick::{AhoCorasick, AhoCorasickKind, Input, MatchKind};
use serde::Deserialize;

/// A letter: a word character that is not a digit or `_`.
const LETTER: &str = r"[^[^\p{L}\p{N}_]\p{Nd}_]";
/// Anything but a letter.
const NOT_LETTER: &str = r"[[^\p{L}\p{N}_]\p{Nd}_]";

/// The words of a lexicon, in Rust regex syntax (a word with a lookaround in fancy-regex syntax), in the order they
/// are tried.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct LexiconWords {
    /// Words that match only as whole words.
    pub bounded: Vec<String>,
    /// Words that match anywhere.
    pub unbounded: Vec<String>,
}

/// A compiled lexicon.
#[derive(Debug)]
pub struct Lexicon {
    rules: Vec<Gated>,
}

/// A rule and the literal prefixes every match of it starts with.
#[derive(Debug)]
struct Gated {
    rx: Rx,
    /// None: no finite prefix set is known, the rule searches on its own.
    prefixes: Option<AhoCorasick>,
}

impl Gated {
    fn new(spec: &RuleSpec) -> Gated {
        let prefixes = match_prefixes(spec, PREFIX_LEN).and_then(|lits| {
            AhoCorasick::builder()
                .match_kind(MatchKind::LeftmostFirst)
                .kind(Some(AhoCorasickKind::DFA))
                .build(&lits)
                .ok()
        });
        Gated { rx: Rx::from_spec(spec), prefixes }
    }

    /// The leftmost match in `pos..end`: the first start where a prefix occurs and the rule matches.
    fn find(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let Some(prefixes) = &self.prefixes else { return self.rx.find(t, pos, end) };
        let end = end.min(t.len());
        let hay = t.as_str().as_bytes();
        let end_byte = t.byte(end);
        let mut at = t.byte(pos.min(end));
        while let Some(lit) = prefixes.find(Input::new(hay).span(at..end_byte)) {
            let start = t.char_index(lit.start());
            if let Some(m) = self.rx.find_anchored(t, start, end) {
                return Some(m);
            }
            at = t.byte(start + 1);
        }
        None
    }
}

impl Lexicon {
    /// Compile `words`.
    ///
    /// # Panics
    ///
    /// If a word does not compile.
    #[must_use]
    pub fn new(words: &LexiconWords) -> Lexicon {
        Lexicon { rules: Lexicon::specs(words).iter().map(Gated::new).collect() }
    }

    /// The rules a lexicon compiles to, in priority order.
    #[must_use]
    pub fn specs(words: &LexiconWords) -> Vec<RuleSpec> {
        let mut out = vec![];
        for (part, bounded) in [(&words.bounded, true), (&words.unbounded, false)] {
            for run in part.chunk_by(|a, b| has_lookaround(a) == has_lookaround(b)) {
                out.push(run_spec(run, bounded));
            }
        }
        out
    }

    /// The leftmost match in `pos..end`; at the same start, the word listed first.
    pub fn find(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let mut best: Option<RxMatch> = None;
        for r in &self.rules {
            if let Some(m) = r.find(t, pos, end) {
                if best.as_ref().is_none_or(|b| m.start < b.start) {
                    best = Some(m);
                }
            }
        }
        best
    }

    /// Whether some word matches in `pos..end`.
    pub fn is_match_in(&self, t: &Text, pos: usize, end: usize) -> bool {
        self.rules.iter().any(|r| r.find(t, pos, end).is_some())
    }

    /// Every non-overlapping match in `pos..end`, left to right. Each rule's next match is kept until the scan
    /// passes its start (a later search would find the same one), so every rule reads the text once.
    pub fn find_all(&self, t: &Text, pos: usize, end: usize) -> Vec<RxMatch> {
        let end = end.min(t.len());
        let mut next: Vec<Option<RxMatch>> = self.rules.iter().map(|r| r.find(t, pos, end)).collect();
        let mut out = vec![];
        let mut p = pos;
        while p <= end {
            for (r, slot) in self.rules.iter().zip(next.iter_mut()) {
                if slot.as_ref().is_some_and(|m| m.start < p) {
                    *slot = r.find(t, p, end);
                }
            }
            // the leftmost; at the same start, the rule listed first
            let Some(m) = next.iter().flatten().min_by_key(|m| m.start).cloned() else { break };
            p = if m.end > m.start { m.end } else { m.end + 1 };
            out.push(m);
        }
        out
    }
}

/// Whether a word has a lookaround of its own.
fn has_lookaround(word: &str) -> bool {
    ["(?=", "(?!", "(?<=", "(?<!"].iter().any(|l| word.contains(l))
}

/// One rule for consecutive words of the same kind.
fn run_spec(words: &[String], bounded: bool) -> RuleSpec {
    let body = format!("(?:{})", words.join("|"));
    let boundary = || Before { at: 0, width: 1, negate: true, regex: LETTER.to_owned() };
    if !has_lookaround(&words[0]) {
        let mut spec = RuleSpec::regex(&body);
        if bounded {
            spec.before.push(boundary());
            spec.followed_by = Some(format!(r"(?:{NOT_LETTER}|\z)"));
        }
        return spec;
    }
    let stripped: Vec<String> = words.iter().map(|w| strip_lookarounds(w)).collect();
    let mut spec = RuleSpec {
        backtrack: Some(if bounded { format!("(?<!{LETTER}){body}(?!{LETTER})") } else { body }),
        prefilter: Some(format!("(?:{})", stripped.join("|"))),
        ..RuleSpec::default()
    };
    if bounded {
        spec.before.push(boundary());
    }
    spec
}

/// `word` without its lookaround groups: a superset of what it matches.
fn strip_lookarounds(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..chars.len().min(i + 4)].iter().collect();
        if ["(?=", "(?!", "(?<=", "(?<!"].iter().any(|l| rest.starts_with(l)) {
            i = group_end(&chars, i);
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The index after the group that opens at `open`, skipping escapes and classes.
fn group_end(chars: &[char], open: usize) -> usize {
    let (mut depth, mut class, mut i) = (0usize, false, open);
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '[' if !class => class = true,
            ']' if class => class = false,
            '(' if !class => depth += 1,
            ')' if !class => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lexicon(bounded: &[&str], unbounded: &[&str]) -> Lexicon {
        let own = |v: &[&str]| v.iter().map(|w| (*w).to_owned()).collect();
        Lexicon::new(&LexiconWords { bounded: own(bounded), unbounded: own(unbounded) })
    }

    fn spans(l: &Lexicon, s: &str) -> Vec<(usize, usize)> {
        let t = Text::new(s);
        l.find_all(&t, 0, t.len()).iter().map(|m| (m.start, m.end)).collect()
    }

    #[test]
    fn bounded_words_match_whole_words_only() {
        let l = lexicon(&["car", r"auto[\p{L}\p{N}_]{0,3}"], &[]);
        assert_eq!(spans(&l, "car cars scar auto1 autos autobahn"), [(0, 3), (14, 19), (20, 25)]);
        assert_eq!(spans(&l, "car2 _car"), [(0, 3), (6, 9)], "a digit or '_' is not a letter");
    }

    #[test]
    fn unbounded_words_match_inside_words() {
        let l = lexicon(&[], &["車"]);
        assert_eq!(spans(&l, "私の車です"), [(2, 3)]);
    }

    #[test]
    fn the_first_listed_word_wins_at_the_same_start() {
        let l = lexicon(&["pass", "pass nr"], &[]);
        assert_eq!(spans(&l, "pass nr 5"), [(0, 4)]);
        let l = lexicon(&["pass nr", "pass"], &[]);
        assert_eq!(spans(&l, "pass nr 5"), [(0, 7)]);
    }

    #[test]
    fn bounded_words_are_tried_before_unbounded_ones() {
        let l = lexicon(&["ab"], &["a"]);
        assert_eq!(spans(&l, "ab xab"), [(0, 2), (4, 5)]);
    }

    #[test]
    fn a_word_with_a_lookaround_keeps_its_place_in_the_order() {
        let l = lexicon(&["my", r"(?<!\d )min", "mine"], &[]);
        assert_eq!(spans(&l, "min mine 5 min my"), [(0, 3), (4, 8), (15, 17)]);
        assert_eq!(
            Lexicon::specs(&LexiconWords { bounded: vec!["a".into(), "(?<!x)b".into()], ..Default::default() }).len(),
            2
        );
    }

    #[test]
    fn search_and_is_match_in_look_inside_the_window() {
        let l = lexicon(&["gps"], &[]);
        let t = Text::new("on gps now");
        assert_eq!(l.find(&t, 0, t.len()).map(|m| m.start), Some(3));
        assert!(l.is_match_in(&t, 3, 6));
        assert!(!l.is_match_in(&t, 3, 5), "the window cuts the word");
        let t = Text::new("xgps");
        assert!(!l.is_match_in(&t, 1, 4), "the letter before the window still counts");
    }

    #[test]
    fn lookarounds_are_stripped_for_the_prefilter() {
        assert_eq!(strip_lookarounds(r"(?<![\d.,(])(?:112|911)(?![\d.,])"), "(?:112|911)");
        assert_eq!(strip_lookarounds(r"(?<!\d )min"), "min");
        assert!(!has_lookaround("(?:a|b)") && has_lookaround("x(?=y)"));
    }
}
