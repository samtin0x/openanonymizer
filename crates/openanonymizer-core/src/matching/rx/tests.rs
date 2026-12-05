//! Tests of compiled rules: expected spans, ordered alternations, positions and anchoring, the engine each rule
//! takes, and agreement of every fast path with the backtracking engine.

use super::compile::build_fancy;
use super::*;
use crate::error::Error;
use crate::matching::spec::{After, AtStart, Before as BeforeSpec, RuleSpec};
use crate::text::Text;
use proptest::prelude::*;

fn spans(spec: &RuleSpec, text: &str) -> Vec<(usize, usize)> {
    let t = Text::new(text);
    Rx::from_spec(spec).find_all(&t, 0, t.len()).iter().map(|m| (m.start, m.end)).collect()
}

fn not_before(class: &str) -> BeforeSpec {
    BeforeSpec { at: 0, width: 1, negate: true, regex: class.into() }
}

/// (rule, text, expected spans)
type Case<'a> = (RuleSpec, &'a str, &'a [(usize, usize)]);

/// Every match of each rule on synthetic strings, as a backtracking engine reports them for the pattern with
/// lookarounds in the comment above the case.
#[test]
fn find_all_keeps_the_recorded_spans() {
    let r = RuleSpec::regex;
    let word = r"[\p{L}\p{N}_]";
    let cases: Vec<Case<'_>> = vec![
        // \d+
        (r(r"\d+"), "ab 12 \u{663}\u{664} x", &[(3, 5), (6, 8)]),
        // \w+
        (r(&format!("{word}+")), "caf\u{e9} na\u{ef}ve \u{65e5}\u{672c} 42_x", &[(0, 4), (5, 10), (11, 13), (14, 18)]),
        // \s+
        (r(r"[\s\x1c-\x1f]+"), "a\u{a0}b\u{2003}c\u{1c}d", &[(1, 2), (3, 4), (5, 6)]),
        // \bfoo\b
        (r(r"\bfoo\b"), "foo food \u{e9}foo foo", &[(0, 3), (14, 17)]),
        // (?<![A-Za-z])id(?![a-z])
        (
            RuleSpec { before: vec![not_before("[A-Za-z]")], ..r("id").followed_by(r"(?:[^a-z]|\z)") },
            "id kid idx ID id.",
            &[(0, 2), (14, 16)],
        ),
        // straße, case-insensitive
        (r("stra\u{df}e").ignore_case(), "STRA\u{df}E stra\u{df}e", &[(0, 6), (7, 13)]),
        // (?P<y>\d{4})-(?P<m>\d\d)
        (r(r"(?P<y>\d{4})-(?P<m>\d\d)"), "on 2024-05 and 1999-12", &[(3, 10), (15, 22)]),
        // a(?=b)
        (r("a").followed_by("b"), "ac ab aab", &[(3, 4), (7, 8)]),
        // (?<=\$)\d+
        (
            RuleSpec { before: vec![BeforeSpec { at: 0, width: 1, negate: false, regex: r"\$".into() }], ..r(r"\d+") },
            "cost $42 or 17",
            &[(6, 8)],
        ),
        // x*
        (r("x*"), "axxb", &[(0, 0), (1, 3), (3, 3), (4, 4)]),
        // ^\w+$
        (r(&format!(r"\A{word}+")).followed_by(r"\n?\z"), "word", &[(0, 4)]),
        // end$
        (r("end").followed_by(r"\n?\z"), "the end\n", &[(4, 7)]),
        // (\w)\1
        (
            RuleSpec {
                backtrack: Some(format!(r"({word})\1")),
                prefilter: Some(format!("({word}).*?")),
                ..RuleSpec::default()
            },
            "abccdeef",
            &[(2, 4), (5, 7)],
        ),
        // (?:ab|a)(?:c|bcd)
        (r("(?:ab|a)(?:c|bcd)"), "abcd", &[(0, 3)]),
        // [^\W\d_]+
        (r(r"[^[^\p{L}\p{N}_]\p{Nd}_]+"), "ab1_\u{e9}\u{df}2", &[(0, 2), (4, 6)]),
        // \d{2,}?
        (r(r"\d{2,}?"), "12345", &[(0, 2), (2, 4)]),
        ("\u{1f600}".into(), "x\u{1f600}y", &[(1, 2)]),
    ];
    for (spec, text, want) in &cases {
        assert_eq!(spans(spec, text), *want, "{spec:?} on {text:?}");
    }
}

/// `(?<![a-z])(?:abc|ab)(?![a-z])|(?:bc|b)` as two branches: the leftmost start wins, then the earlier branch.
#[test]
fn any_of_is_an_ordered_alternation() {
    let word =
        RuleSpec { before: vec![not_before("[a-z]")], ..RuleSpec::regex("abc|ab").followed_by(r"(?:[^a-z]|\z)") };
    let spec = RuleSpec { any_of: vec![word, RuleSpec::regex("bc|b")], ..RuleSpec::default() };
    // the leftmost match of any branch, the earlier branch at the same start
    assert_eq!(spans(&spec, "abc ab xabc abd b"), [(0, 3), (4, 6), (9, 11), (13, 14), (16, 17)]);
    assert_eq!(spans(&spec, "zab ab"), [(2, 3), (4, 6)]);
    assert_eq!(spans(&spec, "abcd"), [(1, 3)]);
    let rx = Rx::from_spec(&spec);
    let at = |s: &str| Text::new(s);
    assert!(rx.find_anchored(&at("abd"), 0, 3).is_none());
    assert_eq!(rx.find_exact(&at("ab"), 0, 2).map(|m| (m.start, m.end)), Some((0, 2)));
    assert_eq!(rx.find_anchored(&at("bc"), 0, 2).map(|m| (m.start, m.end)), Some((0, 2)));
    assert_eq!(rx.engine(), "regex");
    assert!(Rx::try_from_spec(&RuleSpec { never: true, ..spec }).is_err(), "branches and other fields");
}

#[test]
fn any_of_takes_the_leftmost_match_then_the_earlier_branch() {
    let alt = |a: &str, b: &str| {
        Rx::from_spec(&RuleSpec { any_of: vec![RuleSpec::regex(a), RuleSpec::regex(b)], ..RuleSpec::default() })
    };
    let spans = |rx: &Rx, s: &str| {
        let t = Text::new(s);
        rx.find_all(&t, 0, t.len()).iter().map(|m| (m.start, m.end)).collect::<Vec<_>>()
    };
    assert_eq!(spans(&alt("bc", "ab"), "abc abc"), [(0, 2), (4, 6)]);
    assert_eq!(spans(&alt("ab", "abc"), "abc"), [(0, 2)]);
    assert_eq!(spans(&alt("abc", "ab"), "abc"), [(0, 3)]);
    assert_eq!(spans(&alt("aba", "ba"), "ababa"), [(0, 3), (3, 5)]);
}

impl From<&str> for RuleSpec {
    fn from(regex: &str) -> RuleSpec {
        RuleSpec::regex(regex)
    }
}

#[test]
fn search_respects_pos_and_end() {
    let rx = Rx::new(r"\d+");
    let t = Text::new("\u{e9} 12 345 6789");
    let at = |pos, end| rx.find(&t, pos, end).map(|m| (m.start, m.end));
    assert_eq!(at(0, t.len()), Some((2, 4)));
    assert_eq!(at(3, t.len()), Some((3, 4)), "a match may start mid-number at pos");
    assert_eq!(at(5, 7), Some((5, 7)), "end hides the rest of the number");
    assert_eq!(at(9, 9), None);
    assert_eq!(at(0, 100), Some((2, 4)), "end is clamped");
}

#[test]
fn text_before_pos_is_visible_to_lookbehinds_and_word_boundaries() {
    let t = Text::new("kid id");
    assert_eq!(Rx::new(r"\bid").find(&t, 1, t.len()).map(|m| m.start), Some(4));
    let t = Text::new("$42");
    let dollar = BeforeSpec { at: 0, width: 1, negate: false, regex: r"\$".into() };
    let rx = Rx::from_spec(&RuleSpec { before: vec![dollar], ..RuleSpec::regex(r"\d+") });
    assert_eq!(rx.find(&t, 1, t.len()).map(|m| m.start), Some(1));
}

#[test]
fn the_prefilter_gate_keeps_anchored_results() {
    let spec = RuleSpec {
        backtrack: Some(r"\d+(?= ?kg)|ab(?!c)".into()),
        prefilter: Some(r"\d+|ab".into()),
        ..RuleSpec::default()
    };
    let gated = Rx::from_spec(&spec);
    let plain = Rx::from_spec(&spec).without_anchored_prefilter();
    let t = Text::new("12 kg, abc, ab, 7kg x");
    for p in 0..=t.len() {
        let at = |rx: &Rx| rx.find_anchored(&t, p, t.len()).map(|m| (m.start, m.end));
        let full = |rx: &Rx| (p..=t.len()).map(|e| rx.find_exact(&t, p, e).is_some()).collect::<Vec<_>>();
        assert_eq!(at(&gated), at(&plain), "find_anchored {p}");
        assert_eq!(full(&gated), full(&plain), "find_exact {p}");
    }
    assert_eq!(gated.find_anchored(&t, 0, t.len()).map(|m| (m.start, m.end)), Some((0, 2)));
}

#[test]
fn find_anchored_and_find_exact_are_anchored() {
    let rx = Rx::new(r"\d+");
    let t = Text::new("ab12cd");
    assert!(rx.find_anchored(&t, 0, t.len()).is_none());
    assert_eq!(rx.find_anchored(&t, 2, t.len()).map(|m| (m.start, m.end)), Some((2, 4)));
    assert!(rx.find_exact(&t, 2, t.len()).is_none());
    assert_eq!(rx.find_exact(&t, 2, 4).map(|m| (m.start, m.end)), Some((2, 4)));
    assert!(rx.is_full_match("1234") && !rx.is_full_match("1234a"));
    assert!(rx.is_match_at_start("12a") && !rx.is_match_at_start("a12"));
    assert!(rx.is_match_str("a12") && !rx.is_match_str("abc"));
}

#[test]
fn start_checks_past_the_end_do_not_match() {
    let rx = Rx::from_spec(&RuleSpec {
        before: vec![BeforeSpec { at: 2, width: 1, negate: true, regex: "x".into() }],
        ..RuleSpec::regex("ab")
    });
    let t = Text::new("cab");
    assert!(rx.find_anchored(&t, 2, t.len()).is_none());
    assert!(rx.find_exact(&t, 3, t.len()).is_none());
    assert_eq!(rx.find_anchored(&t, 1, t.len()).map(|m| (m.start, m.end)), Some((1, 3)));
}

#[test]
fn groups_and_last_named_group() {
    let rx = Rx::new(r"(?P<y>\d{4})-(?P<m>\d\d)(?:-(?P<d>\d\d))?");
    let t = Text::new("\u{e9}\u{e9} 2024-05");
    let m = rx.find(&t, 0, t.len()).unwrap();
    assert_eq!((m.start, m.end), (3, 10));
    assert_eq!(m.group(1), Some((3, 7)));
    assert_eq!(m.named("m"), Some((8, 10)));
    assert_eq!(m.named("d"), None, "an unmatched optional group");
    assert_eq!(m.as_str(&t), "2024-05");
    assert_eq!(rx.group_index("d"), Some(3));
    let alt = Rx::new(r"(?P<num>\d+)|(?P<word>[a-z]+)");
    let t = Text::new("abc");
    assert_eq!(alt.find(&t, 0, t.len()).unwrap().last_named_group(), Some("word"));
    let tail = Rx::from_spec(&RuleSpec::regex(r"(?P<v>\d+)").followed_by(r"\n?\z"));
    let t = Text::new("x 42\n");
    let m = tail.find(&t, 0, t.len()).unwrap();
    assert_eq!(((m.start, m.end), m.named("v")), ((2, 4), Some((2, 4))), "the consumed tail is not reported");
}

#[test]
fn replace_all_replaces_every_match() {
    assert_eq!(Rx::new(r"[^\p{L}\p{N}_]").replace_all("a-b c.\u{e9}!", ""), "abc\u{e9}");
    assert_eq!(Rx::new(r"\d").replace_all("no digits", "#"), "no digits");
}

#[test]
fn engine_choice() {
    assert_eq!(Rx::new(r"\d{3}").engine(), "regex");
    let checked = RuleSpec {
        after: vec![After { negate: true, rule: RuleSpec::regex("ab") }],
        backtrack: Some("a+(?!ab)".into()),
        ..RuleSpec::regex("a+")
    };
    assert_eq!(Rx::from_spec(&checked).engine(), "regex+checks");
    let bt = RuleSpec { backtrack: Some(r"(a)\1".into()), ..RuleSpec::default() };
    assert_eq!(Rx::from_spec(&bt).engine(), "backtrack");
}

#[test]
fn invalid_rules_are_errors_not_panics() {
    for p in [r"(", r"a{2,1}", r"[z-a]", r"(?P<n>a)(?P<n>b)"] {
        match Rx::try_from_spec(&RuleSpec::regex(p)) {
            Err(Error::Pattern { name, .. }) => assert_eq!(name, p),
            Err(e) => panic!("{p:?}: not a pattern error: {e}"),
            Ok(_) => panic!("{p:?} compiled"),
        }
    }
    let unchecked = RuleSpec { after: vec![After::default()], ..RuleSpec::regex("a") };
    assert!(Rx::try_from_spec(&unchecked).is_err(), "an end check without its fallback");
    assert!(Rx::try_from_spec(&RuleSpec::default()).is_err(), "no pattern at all");
}

/// The cue-dispatch prefix gate drops every start where none of these prefixes occurs, so the set must be
/// exact: a missing prefix would silently lose detections.
#[test]
fn match_prefixes_lists_the_literal_starts() {
    let v = |xs: &[&[u8]]| Some(xs.iter().map(|x| x.to_vec()).collect::<Vec<_>>());
    let p = |s: &str| match_prefixes(&RuleSpec::regex(s), 8);
    assert_eq!(p("(?:iban|ibn)[: ]"), v(&[b"iban ", b"iban:", b"ibn ", b"ibn:"]));
    assert_eq!(match_prefixes(&RuleSpec::regex("abcdefghij"), 4), v(&[b"abcd"]), "truncated to max_len");
    assert_eq!(p(r"[\p{L}\p{N}_]+"), None, "no finite prefix set");
    assert_eq!(p(r"[^\s\S]"), v(&[]), "the empty language: the gate rejects every start");
    let backref =
        RuleSpec { backtrack: Some(r"(a)\1".into()), prefilter: Some("(a).*?".into()), ..RuleSpec::default() };
    assert_eq!(match_prefixes(&backref, 8), None, "a backreference has no exact superset");
    let looks = RuleSpec {
        backtrack: Some("(?:ab(?!c)|ad)".into()),
        prefilter: Some("(?:ab|ad)".into()),
        ..RuleSpec::default()
    };
    assert_eq!(match_prefixes(&looks, 8), v(&[b"ab", b"ad"]));
}

// ---- the checks in code agree with the backtracking engine ------------------------------------------------------
// Class runs and sequences matched in code, start checks, consumed tails (one character, the end of the text,
// general), end checks with their fallback, the candidate-start scan and the digit-run gate must give exactly
// the spans that the lookaround pattern gives on the backtracking engine.

/// The search, anchored and full-match fancy-regex regexes of a pattern: the oracle of the fast paths.
fn reference(p: &str) -> [fancy_regex::Regex; 3] {
    let src = format!("(?:{p})");
    [src.clone(), format!("\\G{src}"), format!("\\G{src}\\z")].map(|x| build_fancy(&x).expect("reference"))
}

/// `find`, `find_anchored` and `find_exact` at every `pos <= end` against the fancy-regex oracle.
fn agrees(rx: &Rx, reference: &[fancy_regex::Regex; 3], s: &str) -> Result<(), TestCaseError> {
    let t = Text::new(s);
    let span = |m: Option<RxMatch>| m.map(|m| (m.start, m.end));
    for end in 0..=t.len() {
        let hay = &s[..t.byte(end)];
        let want = |re: &fancy_regex::Regex, pos: usize| {
            let m = re.find_from_pos(hay, t.byte(pos)).expect("no backtrack limit on short texts");
            m.map(|m| (t.char_index(m.start()), t.char_index(m.end())))
        };
        for pos in 0..=end {
            let at = (&rx.pattern, s, pos, end);
            prop_assert_eq!(span(rx.find(&t, pos, end)), want(&reference[0], pos), "find {:?}", at);
            prop_assert_eq!(span(rx.find_anchored(&t, pos, end)), want(&reference[1], pos), "find_anchored {:?}", at);
            prop_assert_eq!(span(rx.find_exact(&t, pos, end)), want(&reference[2], pos), "find_exact {:?}", at);
        }
    }
    Ok(())
}

/// Letters, digits (ASCII and `\u{663}`), separators, a non-ASCII letter and a newline; the characters the
/// rules below look for are repeated so that their matches are common.
fn texts() -> impl Strategy<Value = String> {
    const ALPHABET: &[char] = &[
        'a', 'a', 'b', 'd', 'd', 'i', 'i', 'x', 'x', 'Z', 'q', '0', '1', '2', '7', '9', '9', '\u{663}', ' ', ',', ';',
        '-', '-', '.', '_', '\u{e9}', '\n',
    ];
    proptest::collection::vec(proptest::sample::select(ALPHABET), 0..20).prop_map(|v| v.into_iter().collect())
}

type Uses = fn(&Rx) -> bool;

/// (rule, the same pattern with lookarounds, the path the rule must take)
#[allow(clippy::too_many_lines, reason = "a table of cases, one rule per entry")]
fn cases() -> Vec<(RuleSpec, &'static str, Uses)> {
    let r = RuleSpec::regex;
    vec![
        (r("[0-9A-Za-z]+"), "[0-9A-Za-z]+", |rx| matches!(rx.simple, Some(Simple::Run { .. }))),
        (r(r"[A-Za-z0-9][.\-_]"), r"[A-Za-z0-9][.\-_]", |rx| matches!(rx.simple, Some(Simple::Seq(_)))),
        (
            RuleSpec {
                before: vec![not_before("[A-Za-z0-9]")],
                scan_starts: Some("[A-Za-z0-9]".into()),
                ..r("[A-Za-z0-9]{8,80}")
            },
            "(?<![A-Za-z0-9])[A-Za-z0-9]{8,80}",
            |rx| rx.fast.as_ref().is_some_and(|f| f.scan_first.is_some()),
        ),
        (
            RuleSpec {
                before: vec![not_before(r"[^[^\p{L}\p{N}_]\p{Nd}_]")],
                scan_starts: Some(r"[\p{L}\p{N}_]".into()),
                ..r(r"(?:dd|ad[\p{L}\p{N}_]*|xi)").followed_by(r"(?:[[^\p{L}\p{N}_]\p{Nd}_]|\z)")
            },
            r"(?<![^[^\p{L}\p{N}_]\p{Nd}_])(?:dd|ad[\p{L}\p{N}_]*|xi)(?![^[^\p{L}\p{N}_]\p{Nd}_])",
            |rx| rx.fast.as_ref().is_some_and(|f| f.scan_gate.is_some()),
        ),
        (r("id").followed_by(r"(?:[^a-z]|\z)"), "id(?![a-z])", |rx| {
            rx.fast.as_ref().is_some_and(|f| matches!(f.tail, Tail::OneChar { or_end: true }))
        }),
        (r("xd").followed_by("[0-9]"), "xd(?=[0-9])", |rx| {
            rx.fast.as_ref().is_some_and(|f| matches!(f.tail, Tail::OneChar { or_end: false }))
        }),
        (r(r"\d+").followed_by(r"\n?\z"), r"\d+(?=\n?\z)", |rx| {
            rx.fast.as_ref().is_some_and(|f| matches!(f.tail, Tail::General { .. }))
        }),
        (r(r"[a\d]{2}").followed_by(r"(?:\z|[.\-](?:\z|\D)|[^\d.\-])"), r"[a\d]{2}(?!\d)(?![.\-]\d)", |rx| {
            rx.engine() == "regex"
        }),
        (
            RuleSpec { at_start: vec![AtStart { at: 2, negate: true, rule: r(r"\d\d") }], ..r(r"[a-z]{2}\d") },
            r"[a-z]{2}(?!\d\d)\d",
            |rx| rx.engine() == "regex" && !rx.starts.ahead.is_empty(),
        ),
        (
            RuleSpec {
                after: vec![After { negate: true, rule: r("ab") }],
                backtrack: Some("a+(?!ab)".into()),
                ..r("a+")
            },
            "a+(?!ab)",
            |rx| rx.engine() == "regex+checks",
        ),
        (
            RuleSpec { backtrack: Some(r"(a)x\1".into()), prefilter: Some("(a)x.*?".into()), ..RuleSpec::default() },
            r"(a)x\1",
            |rx| rx.engine() == "backtrack",
        ),
        (r(r"\d{4}-\d\d"), r"\d{4}-\d\d", |rx| rx.min_digit_run == 4),
        (scanned_words(), r"(?<![a-z])(?:dix|di|ad)(?![a-z])", |rx| {
            rx.fast.as_ref().is_some_and(|f| f.scan_gate.is_some())
        }),
        (
            RuleSpec { any_of: vec![scanned_words(), r("q9|9")], ..RuleSpec::default() },
            r"(?<![a-z])(?:dix|di|ad)(?![a-z])|(?:q9|9)",
            |rx| rx.branches.len() == 2,
        ),
    ]
}

/// A word list matched at word starts, behind its literal-prefix gate.
fn scanned_words() -> RuleSpec {
    RuleSpec {
        before: vec![not_before("[a-z]")],
        scan_starts: Some("[a-z]".into()),
        ..RuleSpec::regex("dix|di|ad").followed_by(r"(?:[^a-z]|\z)")
    }
}

/// Each rule takes the path it names (checked first, so the test cannot pass by an unexpected fallback).
#[test]
fn checks_agree_with_the_backtracking_engine() {
    for (spec, lookaround, uses) in cases() {
        let rx = Rx::from_spec(&spec);
        assert!(uses(&rx), "{spec:?} does not take its path (engine {})", rx.engine());
        let reference = reference(lookaround);
        proptest!(ProptestConfig::with_cases(64), |(s in texts())| agrees(&rx, &reference, &s)?);
    }
}

/// The fixed cases that the generated texts reach only by chance: a tail at the very end of the text (with and
/// without `end`), a long run for the candidate scan and the digit-run gate's edge.
#[test]
fn checks_agree_on_edge_texts() {
    let texts: &[&str] = &[
        "id",
        "kid",
        "idx id",
        "id\n",
        "\u{e9}id",
        "abcd1234",
        "_abcdefgh9",
        "x.abcdefghij",
        "123-45",
        "1234-56",
        "12 345-67",
        "\u{663}123-45 6789-01",
        "aab",
        "aaab",
        "abaa",
        "42\n",
        "42\n\n",
        "a1.",
        "a1-2",
        "ax a",
    ];
    for (spec, lookaround, _) in cases() {
        let rx = Rx::from_spec(&spec);
        let reference = reference(lookaround);
        for s in texts {
            agrees(&rx, &reference, s).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}
