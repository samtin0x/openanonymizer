//! The golden check of Full mode, which runs the judge model.
//!
//! Its span file (`full.jsonl`) adds to each line the candidates the judge scored:
//! `"judge": [[start, end, group, probability], ...]`. The check compares the spans as for Fast mode, the
//! candidates by span and group, and their probabilities. A span difference is allowed only when it is a model
//! match whose candidate both sides scored within [`TOLERANCE`] of the threshold on one side: ONNX Runtime builds
//! differ in the last bits of a probability, and a threshold decides on the bit. Every other span difference
//! fails the check: `candidate` (the candidates differ), `probability` (scored apart from the threshold) or `rule`
//! (not a model match).
//!
//! With a judge model that has a name tagger, a line also has the tagger's entities before the thresholds:
//! `"ner": [[start, end, type, score], ...]` (left out when there are none, so the files of a model without a
//! tagger do not change). A model span that is no judge candidate is then classed by the entities of its type that
//! overlap it: `near_threshold` when one side scored one within [`TOLERANCE`] of the tagger's threshold, else
//! `ner_score` (both sides decoded it, scored apart from the threshold) or `ner` (the entities differ).
use super::{parse_spans, read_lines, spans_json, spans_of, write_lines, Golden, Key, SpanReport, Spans};
use crate::corpus;
use openanonymizer_core::judge::ner::{Entity, NerThresholds};
use openanonymizer_core::judge::Scored;
use openanonymizer_core::{Mode, Redactor};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// The span files of Full mode, with their mode.
pub(super) const FILES: [(&str, Mode); 1] = [("full.jsonl", Mode::Full)];

/// How close to the threshold a probability must be for a decision to differ between ONNX Runtime builds.
const TOLERANCE: f64 = 1e-3;

/// A scored candidate: start, end, group, probability.
type Candidate = (usize, usize, String, f64);

/// An entity of the name tagger: start, end, type, score.
type Named = (usize, usize, String, f64);

/// One text of a judge-mode span file.
struct Line {
    spans: Spans,
    judge: Vec<Candidate>,
    ner: Vec<Named>,
}

/// Compares the engine in `mode` with the span file `name`, prints the report and returns its failure, if any.
pub(super) fn check(
    golden: &Golden,
    texts: &[corpus::Entry],
    name: &str,
    mode: Mode,
) -> Result<Option<String>, String> {
    println!("== {name}");
    let expected = read(&golden.file(name))?;
    let redactor = golden.judge_redactor(name, mode)?;
    let got = analyze(&redactor, texts)?;
    let spans = |m: &BTreeMap<Key, Line>| m.iter().map(|(k, l)| (k.clone(), l.spans.clone())).collect();
    let report = SpanReport::compare(&spans(&expected), &spans(&got))?;
    report.print();
    let threshold = mode.threshold().expect("a judge mode has a threshold");
    let judged = JudgeReport::compare(&expected, &got, threshold, redactor.ner_thresholds_in_use());
    judged.print(threshold);
    let failing = judged.failing();
    Ok((failing > 0).then(|| format!("{name}: {failing} differences beyond the threshold tolerance")))
}

/// Rewrites the span file `name` with the engine's output in `mode`.
pub(super) fn update(golden: &Golden, texts: &[corpus::Entry], name: &str, mode: Mode) -> Result<(), String> {
    let got = analyze(&golden.judge_redactor(name, mode)?, texts)?;
    write_lines(&golden.file(name), texts.iter().map(|(set, i, _)| line(set, *i, &got[&(set.clone(), *i)])))
}

/// The engine's spans and scored candidates for every text of the corpus.
fn analyze(r: &Redactor, texts: &[corpus::Entry]) -> Result<BTreeMap<Key, Line>, String> {
    texts
        .par_iter()
        .map(|(set, i, text)| {
            let (found, detail) = r.analyze_detail(text).map_err(|e| format!("{set} #{i}: {e}"))?;
            let spans = spans_of(&found.matches);
            let judge = detail.judged.iter().map(candidate).collect();
            let ner = detail.entities.iter().map(named).collect();
            Ok(((set.clone(), *i), Line { spans, judge, ner }))
        })
        .collect()
}

fn candidate(s: &Scored) -> Candidate {
    (s.start, s.end, s.group.to_owned(), f64::from(s.probability))
}

fn named(e: &Entity) -> Named {
    (e.start, e.end, e.kind.as_str().to_owned(), e.score)
}

/// One line of a judge-mode span file.
fn line(set: &str, i: usize, l: &Line) -> String {
    let spans = spans_json(&l.spans);
    let judge: Vec<Value> = l.judge.iter().map(|(s, e, g, p)| json!([s, e, g, p])).collect();
    let mut row = json!({"set": set, "i": i, "spans": spans, "judge": judge});
    if !l.ner.is_empty() {
        row["ner"] = l.ner.iter().map(|(s, e, t, p)| json!([s, e, t, p])).collect();
    }
    row.to_string()
}

/// The lines of a judge-mode span file, by text.
fn read(path: &Path) -> Result<BTreeMap<Key, Line>, String> {
    let bad = || format!("{}: expected {{\"set\", \"i\", \"spans\", \"judge\"}} lines", path.display());
    let mut out = BTreeMap::new();
    for row in read_lines(path)? {
        let n = |v: &Value| v.as_u64().and_then(|x| usize::try_from(x).ok()).ok_or_else(bad);
        let t = |v: &Value| v.as_str().map(str::to_owned).ok_or_else(bad);
        let key = (t(&row["set"])?, n(&row["i"])?);
        let spans = parse_spans(&row["spans"], bad)?;
        let mut judge = vec![];
        for c in row["judge"].as_array().ok_or_else(bad)? {
            judge.push((n(&c[0])?, n(&c[1])?, t(&c[2])?, c[3].as_f64().ok_or_else(bad)?));
        }
        let mut ner = vec![];
        for c in row.get("ner").map(|v| v.as_array().ok_or_else(bad)).transpose()?.into_iter().flatten() {
            ner.push((n(&c[0])?, n(&c[1])?, t(&c[2])?, c[3].as_f64().ok_or_else(bad)?));
        }
        out.insert(key, Line { spans, judge, ner });
    }
    Ok(out)
}

/// Agreement of the judge's candidates and probabilities, and the class of every span difference.
#[derive(Default)]
struct JudgeReport {
    candidates_both: usize,
    candidates_golden_only: usize,
    candidates_engine_only: usize,
    /// |golden - engine| probability of every candidate both sides scored.
    deltas: Vec<f64>,
    /// Candidates on opposite sides of the threshold.
    flips: usize,
    ner_both: usize,
    ner_golden_only: usize,
    ner_engine_only: usize,
    /// The largest |golden - engine| score of an entity both sides decoded.
    ner_delta: f64,
    /// Span differences by class.
    classes: BTreeMap<&'static str, usize>,
}

impl JudgeReport {
    fn compare(
        golden: &BTreeMap<Key, Line>,
        engine: &BTreeMap<Key, Line>,
        threshold: f64,
        ner: Option<NerThresholds>,
    ) -> JudgeReport {
        let mut report = JudgeReport::default();
        for (key, want) in golden {
            let Some(got) = engine.get(key) else { continue };
            report.candidates(want, got, threshold);
            report.entities(want, got);
            for (span, reason) in span_differences(&want.spans, &got.spans) {
                *report.classes.entry(classify(span, &reason, want, got, threshold, ner)).or_default() += 1;
            }
        }
        report
    }

    fn entities(&mut self, want: &Line, got: &Line) {
        let index = |l: &Line| -> BTreeMap<(usize, usize, String), f64> {
            l.ner.iter().map(|(s, e, t, p)| ((*s, *e, t.clone()), *p)).collect()
        };
        let (w, g) = (index(want), index(got));
        for (k, pw) in &w {
            match g.get(k) {
                Some(pg) => {
                    self.ner_both += 1;
                    self.ner_delta = self.ner_delta.max((pw - pg).abs());
                }
                None => self.ner_golden_only += 1,
            }
        }
        self.ner_engine_only += g.keys().filter(|k| !w.contains_key(*k)).count();
    }

    fn candidates(&mut self, want: &Line, got: &Line, threshold: f64) {
        let index = |l: &Line| -> BTreeMap<(usize, usize, String), f64> {
            l.judge.iter().map(|(s, e, g, p)| ((*s, *e, g.clone()), *p)).collect()
        };
        let (w, g) = (index(want), index(got));
        for (k, pw) in &w {
            match g.get(k) {
                Some(pg) => {
                    self.candidates_both += 1;
                    self.deltas.push((pw - pg).abs());
                    if (*pw >= threshold) != (*pg >= threshold) {
                        self.flips += 1;
                    }
                }
                None => self.candidates_golden_only += 1,
            }
        }
        self.candidates_engine_only += g.keys().filter(|k| !w.contains_key(*k)).count();
    }

    /// The span differences that fail the check.
    fn failing(&self) -> usize {
        self.classes.iter().filter(|(c, _)| **c != "near_threshold").map(|(_, n)| n).sum()
    }

    fn print(&self, threshold: f64) {
        let mut d = self.deltas.clone();
        d.sort_by(f64::total_cmp);
        let q = |p: f64| crate::bench::quantile(&d, p);
        println!(
            "\njudge candidates: both {}  golden_only {}  engine_only {}",
            self.candidates_both, self.candidates_golden_only, self.candidates_engine_only
        );
        println!(
            "probability |golden - engine|: p50 {:.2e}  p99 {:.2e}  max {:.2e};  > {TOLERANCE:e}: {};  decisions at {threshold} \
             that differ: {}",
            q(0.5),
            q(0.99),
            d.last().copied().unwrap_or(0.0),
            d.iter().filter(|&&x| x > TOLERANCE).count(),
            self.flips
        );
        if self.ner_both + self.ner_golden_only + self.ner_engine_only > 0 {
            println!(
                "name tagger entities: both {}  golden_only {}  engine_only {}  max score |golden - engine| {:.2e}",
                self.ner_both, self.ner_golden_only, self.ner_engine_only, self.ner_delta
            );
        }
        println!("span differences by class (only near_threshold is allowed):");
        if self.classes.is_empty() {
            println!("  none");
        }
        for (class, n) in &self.classes {
            println!("  {n:5}  {class}");
        }
    }
}

/// The spans on one side only (or with another value or reason), each with the reason it has where it is found.
fn span_differences<'a>(want: &'a Spans, got: &'a Spans) -> Vec<(&'a (usize, usize, String), String)> {
    let mut out: Vec<_> =
        want.iter().filter(|(k, v)| got.get(*k) != Some(*v)).map(|(k, (_, r))| (k, r.clone())).collect();
    out.extend(got.iter().filter(|(k, _)| !want.contains_key(*k)).map(|(k, (_, r))| (k, r.clone())));
    out
}

/// The class of a span difference: `near_threshold`, `probability`, `candidate`, `ner_score`, `ner` or `rule`.
fn classify(
    span: &(usize, usize, String),
    reason: &str,
    want: &Line,
    got: &Line,
    threshold: f64,
    ner: Option<NerThresholds>,
) -> &'static str {
    if reason != "model" {
        return "rule";
    }
    let p =
        |l: &Line| l.judge.iter().find(|(s, e, g, _)| (*s, *e, g.as_str()) == (span.0, span.1, &span.2)).map(|c| c.3);
    match (p(want), p(got)) {
        (Some(a), Some(b)) if (a - threshold).abs() <= TOLERANCE || (b - threshold).abs() <= TOLERANCE => {
            "near_threshold"
        }
        (Some(_), Some(_)) => "probability",
        (None, None) if want.ner.iter().chain(&got.ner).any(|n| overlaps(n, span)) => {
            classify_named(span, want, got, ner)
        }
        _ => "candidate",
    }
}

/// Whether the entity `n` has the type of `span` and overlaps it.
fn overlaps(n: &Named, span: &(usize, usize, String)) -> bool {
    n.2 == span.2 && n.0 < span.1 && span.0 < n.1
}

/// The class of a model span of the name tagger: `near_threshold` when an entity of its type that overlaps it is
/// scored within [`TOLERANCE`] of the tagger's threshold on either side, else `ner_score` when both sides decoded
/// the same entities, else `ner`.
fn classify_named(span: &(usize, usize, String), want: &Line, got: &Line, ner: Option<NerThresholds>) -> &'static str {
    let of = |l: &Line| -> Vec<Named> { l.ner.iter().filter(|n| overlaps(n, span)).cloned().collect() };
    let (w, g) = (of(want), of(got));
    let tau = ner.map(|t| if span.2 == "PERSON" { t.person } else { t.org });
    if tau.is_some_and(|tau| w.iter().chain(&g).any(|n| (n.3 - tau).abs() <= TOLERANCE)) {
        return "near_threshold";
    }
    let keys = |v: &[Named]| v.iter().map(|n| (n.0, n.1, n.2.clone())).collect::<Vec<_>>();
    if keys(&w) == keys(&g) {
        "ner_score"
    } else {
        "ner"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(ner: &[(usize, usize, &str, f64)]) -> Line {
        let ner = ner.iter().map(|&(s, e, t, p)| (s, e, t.to_owned(), p)).collect();
        Line { spans: Spans::new(), judge: vec![], ner }
    }

    #[test]
    fn a_line_without_tagger_entities_keeps_its_old_form() {
        let plain = super::line("dev", 3, &line(&[]));
        assert_eq!(plain, r#"{"set":"dev","i":3,"spans":[],"judge":[]}"#);
        let tagged = super::line("dev", 3, &line(&[(0, 5, "PERSON", 0.5)]));
        assert!(tagged.ends_with(r#""judge":[],"ner":[[0,5,"PERSON",0.5]]}"#), "{tagged}");
    }

    #[test]
    fn a_name_span_is_classed_by_the_entities_under_it() {
        let tau = Some(NerThresholds { person: 0.8, org: 0.85 });
        let span = (10, 20, "PERSON".to_owned());
        let classify = |w: &Line, g: &Line| classify(&span, "model", w, g, 0.7, tau);
        assert_eq!(
            classify(&line(&[(10, 20, "PERSON", 0.8004)]), &line(&[(10, 20, "PERSON", 0.7996)])),
            "near_threshold"
        );
        assert_eq!(classify(&line(&[(10, 20, "PERSON", 0.9)]), &line(&[(10, 20, "PERSON", 0.5)])), "ner_score");
        assert_eq!(classify(&line(&[(10, 20, "PERSON", 0.9)]), &line(&[(12, 20, "PERSON", 0.9)])), "ner");
        assert_eq!(classify(&line(&[(10, 20, "ORGANIZATION", 0.9)]), &line(&[])), "candidate", "another type");
        assert_eq!(classify(&line(&[]), &line(&[])), "candidate");
        assert_eq!(super::classify(&span, "context", &line(&[]), &line(&[]), 0.7, tau), "rule");
    }
}
