use super::candidates::{candidates, Group};
use super::*;
use crate::{Date, Redactor};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// The values (between `[[` and `]]`) and groups of the candidates of `s`.
fn shapes(s: &str) -> Vec<(String, Group)> {
    let t = Text::new(s);
    candidates(&t, &[]).into_iter().map(|c| (t.sub(c.start, c.end).to_owned(), c.group)).collect()
}

fn owned(v: &[(&str, Group)]) -> Vec<(String, Group)> {
    v.iter().map(|&(s, g)| (s.to_owned(), g)).collect()
}

#[test]
fn digit_runs_are_typed_by_length_and_separators() {
    assert_eq!(
        shapes("ref 4929 3812 7731 0046 and +34 (612) 345-679 or 9876543 kept"),
        owned(&[("4929 3812 7731 0046", Group::Card), ("+34 (612) 345-679", Group::Phone), ("9876543", Group::Id)])
    );
    assert!(shapes("only 12345 here").is_empty(), "fewer than six digits");
    assert_eq!(shapes("x7712345678"), owned(&[("x7712345678", Group::Id)]), "after a letter: a token, not a run");
}

#[test]
fn dates_times_and_ipv4_addresses_are_not_candidates() {
    assert!(shapes("on 2024-06-12 and 12/03/2024 14 from 10.2.33.4").is_empty());
}

#[test]
fn tokens_need_a_letter_and_a_digit() {
    assert_eq!(
        shapes("code AB12-CD34/EF56 and XK5512903, abc123456, ABCDEFGH and A1-"),
        owned(&[("AB12-CD34/EF56", Group::Id), ("XK5512903", Group::Id), ("abc123456", Group::Id)])
    );
    assert!(shapes("Z9Q8").is_empty(), "shorter than six characters");
    let long = "A1B2C3D4E5F6G7H8J9K0L";
    assert!(shapes(long).is_empty(), "21 characters run on past the longest token");
    assert_eq!(shapes("ABC123-DEF456-GHI789-XYZ"), owned(&[("ABC123-DEF456-GHI789", Group::Id)]), "the longest end");
}

#[test]
fn street_names_are_candidates_in_many_languages() {
    assert_eq!(
        shapes("see Calle Mayor 12, 27 Whitmore Road, Petőfi utca 5, Hauptstraße 9 and ul. Długa 3"),
        owned(&[
            ("Calle Mayor", Group::Address),
            ("Whitmore Road", Group::Address),
            ("Petőfi utca", Group::Address),
            ("Hauptstraße", Group::Address),
            ("ul. Długa", Group::Address),
        ])
    );
    assert_eq!(
        shapes("deliver to İmpasse Lune now; ×Main Street; xyz Rue Tolbiac"),
        owned(&[("İmpasse Lune", Group::Address), ("Main Street", Group::Address), ("Rue Tolbiac", Group::Address)]),
        "a dotted capital I is an i of a case-insensitive word"
    );
    assert!(shapes("the Strongest man").is_empty(), "a street word must end the word");
}

#[test]
fn overlapping_shapes_merge_and_take_the_majority_group() {
    // a phone-shaped run that starts inside a street name: one candidate of two shapes, the tie goes to PHONE
    assert_eq!(shapes("Rue X.612 345 678 now"), owned(&[("Rue X.612 345 678", Group::Phone)]));
    assert_eq!(shapes("Calle 612 345 678"), owned(&[("Calle", Group::Address), ("612 345 678", Group::Phone)]));
    assert_eq!(shapes("Rue AB12345"), owned(&[("Rue AB12345", Group::Id)]));
}

#[test]
fn a_shape_a_rule_match_overlaps_is_not_a_candidate() {
    let t = Text::new("ids 9876543 and 1234567");
    let taken = [Match::new(4, 11, "NATIONAL_ID", "9876543", Reason::Checksum)];
    let c: Vec<_> = candidates(&t, &taken).into_iter().map(|c| (c.start, c.end)).collect();
    assert_eq!(c, [(16, 23)]);
}

#[test]
fn the_judge_input_marks_the_value_in_its_context() {
    let t = Text::new("line one\nmy id 9876543\nbye");
    assert_eq!(judge_input(&t, 15, 22, "ID"), "ID: line one ⏎ my id [[9876543]] ⏎ bye");
    let long = Text::new(&format!("{}X123456{}", "a".repeat(100), "b".repeat(100)));
    let input = judge_input(&long, 100, 107, "ID");
    assert_eq!(input, format!("ID: {}[[X123456]]{}", "a".repeat(WINDOW), "b".repeat(WINDOW)));
}

#[test]
fn modes_parse_display_and_have_thresholds() {
    for m in [Mode::Fast, Mode::Full] {
        assert_eq!(m.as_str().parse::<Mode>(), Ok(m));
        assert_eq!(m.to_string(), m.as_str());
    }
    assert_eq!("quick".parse::<Mode>(), Err(Error::InvalidMode { value: "quick".to_owned() }));
    for (former, now) in [("precise", "fast"), ("strict", "full"), ("balanced", "full")] {
        let renamed = former.parse::<Mode>().unwrap_err();
        assert_eq!(renamed, Error::InvalidMode { value: former.to_owned() });
        assert!(renamed.to_string().contains(&format!("mode '{former}' was renamed to '{now}'")), "{renamed}");
    }
    assert_eq!(Mode::default(), Mode::Fast);
    assert_eq!((Mode::Fast.threshold(), Mode::Full.threshold()), (None, Some(0.70)));
    assert!(!Mode::Fast.judges() && Mode::Full.judges());
}

/// A scorer that gives each value a fixed probability (0 for others) and counts its calls.
#[derive(Debug, Default)]
struct Fixed {
    probs: Vec<(&'static str, f32)>,
    calls: AtomicUsize,
    fail: bool,
}

impl Scorer for Fixed {
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.fail {
            return Err(Error::Judge { message: "synthetic failure".to_owned() });
        }
        Ok(inputs
            .iter()
            .map(|s| {
                let v = s.split("[[").nth(1).and_then(|r| r.split("]]").next()).unwrap_or("");
                self.probs.iter().find(|(k, _)| *k == v).map_or(0.0, |&(_, p)| p)
            })
            .collect())
    }
}

fn fixed(probs: &[(&'static str, f32)]) -> Arc<Fixed> {
    Arc::new(Fixed { probs: probs.to_vec(), ..Fixed::default() })
}

fn redactor(mode: Mode, scorer: Arc<Fixed>) -> Redactor {
    Redactor::builder().mode(mode).judge(scorer).today(Date::new(2026, 1, 15).unwrap()).build()
}

fn found(r: &Redactor, text: &str) -> Vec<(String, String, Reason)> {
    r.analyze(text).unwrap().matches.into_iter().map(|m| (m.value, m.kind, m.reason)).collect()
}

const TEXT: &str = "Mi DNI es 12345678Z; ref 9876543 y XK5512903, mail ana.example@example.org";

#[test]
fn the_judge_adds_candidates_at_the_mode_threshold() {
    let probs = [("9876543", 0.75), ("XK5512903", 0.5)];
    let fast = found(&redactor(Mode::Fast, fixed(&probs)), TEXT);
    let full = found(&redactor(Mode::Full, fixed(&probs)), TEXT);
    let model = |v: &str| (v.to_owned(), "ID".to_owned(), Reason::Model);
    assert_eq!(fast.len(), 2, "{fast:?}");
    assert_eq!(full.len(), 3);
    assert!(full.contains(&model("9876543")) && !full.contains(&model("XK5512903")));
    for m in &fast {
        assert!(full.contains(m), "the judge keeps every rule match: {m:?}");
    }
}

#[test]
fn the_threshold_is_inclusive_and_compared_in_double_precision() {
    let at = found(&redactor(Mode::Full, fixed(&[("9876543", 0.70)])), TEXT);
    assert!(at.iter().all(|m| m.0 != "9876543"), "0.70 in f32 is below 0.70 in f64");
    let above = found(&redactor(Mode::Full, fixed(&[("9876543", 0.700_001)])), TEXT);
    assert!(above.iter().any(|m| m.0 == "9876543"));
}

#[test]
fn fast_mode_never_calls_the_judge() {
    let s = fixed(&[("9876543", 1.0)]);
    let r = redactor(Mode::Fast, Arc::clone(&s));
    r.analyze(TEXT).unwrap();
    assert_eq!(s.calls.load(Ordering::Relaxed), 0);
    let b = redactor(Mode::Full, Arc::clone(&s));
    b.analyze("no candidate in here").unwrap();
    assert_eq!(s.calls.load(Ordering::Relaxed), 0, "a text without candidates is not scored");
    b.analyze(TEXT).unwrap();
    assert_eq!(s.calls.load(Ordering::Relaxed), 1, "all candidates of a text in one batch");
}

#[test]
fn a_judge_failure_fails_the_call() {
    let s = Arc::new(Fixed { fail: true, ..Fixed::default() });
    let r = redactor(Mode::Full, s);
    assert_eq!(r.analyze(TEXT).unwrap_err(), Error::Judge { message: "synthetic failure".to_owned() });
    assert!(r.redact(TEXT).is_err());
    assert!(r.redact_messages_json(r#"[{"role": "user", "content": "ref 9876543"}]"#).is_err());
}

#[test]
fn a_scorer_with_the_wrong_count_is_an_error() {
    #[derive(Debug)]
    struct Short;
    impl Scorer for Short {
        fn score(&self, _: &[String]) -> Result<Vec<f32>, Error> {
            Ok(vec![])
        }
    }
    let r = Redactor::builder().mode(Mode::Full).judge(Arc::new(Short)).build();
    assert!(matches!(r.analyze(TEXT), Err(Error::Judge { .. })));
}

#[test]
fn full_mode_leaves_the_strict_rule_switches_to_the_builder() {
    let r = redactor(Mode::Full, fixed(&[]));
    assert!(!r.strict());
    assert!(found(&r, "the value 123456782 was printed").is_empty());
    let switched = r.to_builder().strict(true).build();
    assert!(switched.strict() && switched.mode() == Mode::Full);
    // a checksum pass without a label: taken by the strict rules, not by the judge
    let ms = found(&switched, "the value 123456782 was printed");
    assert_eq!(ms, [("123456782".to_owned(), "NL_BSN".to_owned(), Reason::Checksum)]);
}

#[test]
fn chat_requests_use_the_judge() {
    let r = redactor(Mode::Full, fixed(&[("9876543", 0.9)]));
    let out = r.redact_messages_json(r#"[{"role": "user", "content": "my ref 9876543 ok"}]"#).unwrap();
    assert!(out.contains("my ref <ID_1> ok"), "{out}");
}

#[test]
fn a_judge_mode_without_a_model_fails_when_built() {
    let missing = Redactor::builder().mode(Mode::Full).judge_model("/nonexistent/judge/model").try_build();
    assert!(matches!(missing, Err(Error::JudgeModel { .. })), "{missing:?}");
    let err = missing.unwrap_err().to_string();
    assert!(err.starts_with("no judge model: "), "{err}");
    let fast = Redactor::builder().mode(Mode::Fast).judge_model("/nonexistent/judge/model").try_build();
    assert!(fast.is_ok(), "Fast mode never loads a model");
}

#[test]
fn the_runtime_library_option_loads_nothing_when_built() {
    let library = "/nonexistent/onnxruntime/libonnxruntime.so";
    assert!(Redactor::builder().mode(Mode::Fast).onnxruntime(library).try_build().is_ok());
    let s = fixed(&[("9876543", 0.9)]);
    let r = Redactor::builder().mode(Mode::Full).onnxruntime(library).judge(s.clone()).try_build().unwrap();
    assert_eq!(found(&r, "my ref 9876543 ok").len(), 1, "a scorer of one's own needs no runtime");
    let missing = Redactor::builder().mode(Mode::Full).onnxruntime(library).judge_model("/nonexistent/judge");
    assert!(matches!(missing.try_build(), Err(Error::JudgeModel { .. })), "the model is still checked");
}

#[test]
#[should_panic(expected = "no judge model")]
fn build_panics_where_try_build_fails() {
    let _ = Redactor::builder().mode(Mode::Full).judge_model("/nonexistent/judge/model").build();
}

#[test]
fn a_rebuilt_redactor_shares_its_judge() {
    let s = fixed(&[("9876543", 0.9)]);
    let r = redactor(Mode::Full, Arc::clone(&s)).to_builder().spoken(false).build();
    assert_eq!(r.mode(), Mode::Full);
    r.analyze(TEXT).unwrap();
    assert_eq!(s.calls.load(Ordering::Relaxed), 1);
}

#[test]
fn the_scored_candidates_are_reported() {
    let r = redactor(Mode::Full, fixed(&[("9876543", 0.9)]));
    let (analysis, scored) = r.analyze_scored(TEXT).unwrap();
    let got: Vec<_> = scored.iter().map(|s| (s.start, s.end, s.group, s.probability)).collect();
    assert_eq!(got, [(25, 32, "ID", 0.9), (35, 44, "ID", 0.0)]);
    assert_eq!(analysis.matches.iter().filter(|m| m.reason == Reason::Model).count(), 1);
}

#[test]
fn try_warm_up_loads_the_judge() {
    #[derive(Debug)]
    struct Unloadable;
    impl Scorer for Unloadable {
        fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error> {
            Ok(vec![0.0; inputs.len()])
        }
        fn warm_up(&self) -> Result<(), Error> {
            Err(Error::Judge { message: "no runtime".to_owned() })
        }
    }
    let judged = Redactor::builder().mode(Mode::Full).judge(Arc::new(Unloadable)).build();
    assert_eq!(judged.try_warm_up(), Err(Error::Judge { message: "no runtime".to_owned() }));
    let fast = Redactor::builder().judge(Arc::new(Unloadable)).build();
    assert_eq!(fast.try_warm_up(), Ok(()), "Fast mode loads no judge");
}
