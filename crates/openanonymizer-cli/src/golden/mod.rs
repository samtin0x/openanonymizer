//! `golden-check` and `golden-update`: the engine's output on a corpus against expected outputs recorded earlier.
//!
//! A golden directory recorded on a private corpus holds its text, so it lives outside the repository; the one of
//! the synthetic texts is `crates/openanonymizer-core/tests/fixtures/golden`. Its files:
//! - `manifest.json`: `{"corpus": [PATH, ...], "today": "YYYY-MM-DD"}`, the corpus files in order (a relative
//!   path is relative to the directory) and the date the date-dependent checks use;
//! - `fast.jsonl` (Fast mode) and `strict.jsonl` (Fast mode with the strict rule switches): one line per corpus
//!   text, in corpus order, `{"set", "i", "spans": [[start, end, type, value, reason], ...]}` (code-point offsets);
//! - `messages.jsonl`: one line per chat request, `{"set", "i", "shape", "req", "out"}`, where `out` holds the
//!   redacted `messages`, the `findings` and the `placeholders` table of `redact_messages`.
//!
//! The check compares every span by (start, end, type), then its value and reason, and classifies each difference
//! by type: `engine_only` / `golden_only` with a span of the other side at the same place but another type, an
//! overlapping span, or nothing; `value` / `reason` for the same span with another value or reason. Requests are
//! compared on their findings, their placeholder tables and their redacted messages. The report holds counts only.
//!
//! A directory may also record Full mode, which runs the judge model (`full.jsonl`, [`judge`]); it is checked when
//! its file is there, with the model in `OPENANONYMIZER_JUDGE_DIR` (else the cached, published model). A file under
//! a former mode name fails both commands until it is renamed ([`RETIRED`]).
mod judge;

use crate::corpus;
use openanonymizer_core::{Date, Match, Mode, Redactor, RedactorBuilder};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Environment variable naming the golden directory.
pub(crate) const DIR_ENV: &str = "OPENANONYMIZER_GOLDEN_DIR";

/// The two rule runs a golden directory records, with their file names: Fast mode, without and with the strict
/// rule switches.
const MODES: [(&str, bool); 2] = [("fast.jsonl", false), ("strict.jsonl", true)];

/// The span files under a former mode name, the file each one becomes and why, in the order they are checked.
/// `balanced.jsonl` recorded what Full mode is now; a `strict_judge.jsonl` next to it recorded a removed mode, and
/// one without it recorded Full mode under its former name `strict`.
const RETIRED: [(&str, &str, &str); 3] = [
    (
        "balanced.jsonl",
        "full.jsonl",
        "records the former Balanced mode, now Full mode (a strict_judge.jsonl next to it recorded a removed mode: \
         delete it)",
    ),
    ("strict_judge.jsonl", "full.jsonl", "records Full mode under its former name strict"),
    ("precise.jsonl", "fast.jsonl", "records Fast mode under its former name precise"),
];
const MESSAGES: &str = "messages.jsonl";
const MANIFEST: &str = "manifest.json";

/// A text's key: (set name, index in its file).
type Key = (String, usize);
/// A span's key: (start, end, type).
type SpanKey = (usize, usize, String);
/// The spans of one text: their value and reason by key.
type Spans = BTreeMap<SpanKey, (String, String)>;

/// A golden directory: where it is, which corpus it was recorded on, and on which day.
struct Golden {
    dir: PathBuf,
    corpus: Vec<PathBuf>,
    today: Date,
    /// The options every redactor of the check starts from (the person finders).
    base: RedactorBuilder,
}

impl Golden {
    /// The golden directory `explicit`, else the one in [`DIR_ENV`]; `corpus` overrides the manifest's files.
    fn open(explicit: Option<&str>, corpus: &[PathBuf], base: &RedactorBuilder) -> Result<Golden, String> {
        let dir = match explicit {
            Some(d) => PathBuf::from(d),
            None => std::env::var_os(DIR_ENV)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| format!("no golden directory: pass --dir DIR or set {DIR_ENV}"))?,
        };
        let path = dir.join(MANIFEST);
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest: Value = serde_json::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
        let today = manifest["today"]
            .as_str()
            .and_then(|s| s.parse::<Date>().ok())
            .ok_or_else(|| format!("{}: no \"today\" date (YYYY-MM-DD)", path.display()))?;
        let corpus = if corpus.is_empty() {
            manifest["corpus"]
                .as_array()
                .and_then(|a| a.iter().map(|p| p.as_str().map(|p| dir.join(p))).collect::<Option<Vec<_>>>())
                .ok_or_else(|| format!("{}: no \"corpus\" list of paths", path.display()))?
        } else {
            corpus.to_vec()
        };
        let golden = Golden { dir, corpus, today, base: base.clone() };
        golden.check_names()?;
        Ok(golden)
    }

    fn redactor(&self, strict: bool) -> Redactor {
        self.base.clone().strict(strict).today(self.today).build()
    }

    /// The redactor of a judge mode, with the model in `OPENANONYMIZER_JUDGE_DIR`, else the cached, published model.
    fn judge_redactor(&self, name: &str, mode: Mode) -> Result<Redactor, String> {
        self.base.clone().mode(mode).today(self.today).try_build().map_err(|e| format!("{name}: {e}"))
    }

    /// An error while the directory holds a span file under a former mode name ([`RETIRED`]).
    fn check_names(&self) -> Result<(), String> {
        match RETIRED.into_iter().find(|(old, _, _)| self.file(old).exists()) {
            Some((old, new, why)) => {
                Err(format!("{}: {old} {why}; rename it to {new} and run again", self.dir.display()))
            }
            None => Ok(()),
        }
    }

    /// The span files of Full mode that this directory holds.
    fn judge_files(&self) -> Vec<(&'static str, Mode)> {
        judge::FILES.into_iter().filter(|(name, _)| self.file(name).exists()).collect()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// Compares the engine with the golden directory and prints the report; returns what differs (empty: nothing).
pub(crate) fn check(dir: Option<&str>, corpus: &[PathBuf], base: &RedactorBuilder) -> Result<Vec<String>, String> {
    let golden = Golden::open(dir, corpus, base)?;
    let texts = corpus::load(&golden.corpus)?;
    let mut failures = vec![];
    for (name, strict) in MODES {
        println!("== {name}");
        let expected = read_spans(&golden.file(name))?;
        let report = SpanReport::compare(&expected, &analyze(&golden.redactor(strict), &texts)?)?;
        report.print();
        if report.differences() > 0 {
            failures.push(format!("{name}: {} differences", report.differences()));
        }
    }
    println!("== {MESSAGES}");
    let requests = read_lines(&golden.file(MESSAGES))?;
    let report = MessageReport::compare(&golden.redactor(false), &requests)?;
    report.print();
    if !report.agrees() {
        failures.push(format!("{MESSAGES}: {}", report.summary()));
    }
    for (name, mode) in golden.judge_files() {
        failures.extend(judge::check(&golden, &texts, name, mode)?);
    }
    if failures.is_empty() {
        println!("golden: no differences ({})", golden.dir.display());
    }
    Ok(failures)
}

/// Rewrites the expected outputs of the golden directory with the engine's, after a deliberate change.
pub(crate) fn update(dir: Option<&str>, corpus: &[PathBuf], base: &RedactorBuilder) -> Result<(), String> {
    let golden = Golden::open(dir, corpus, base)?;
    let judged = golden.judge_files();
    let texts = corpus::load(&golden.corpus)?;
    for (name, strict) in MODES {
        let found = analyze(&golden.redactor(strict), &texts)?;
        write_lines(
            &golden.file(name),
            texts.iter().map(|(set, i, _)| span_line(set, *i, &found[&(set.clone(), *i)])),
        )?;
    }
    let path = golden.file(MESSAGES);
    let requests = read_lines(&path)?;
    let r = golden.redactor(false);
    let rows = requests
        .par_iter()
        .map(|rec| {
            let mut row = rec.clone();
            row["out"] = redact_request(&r, &rec["req"])?;
            Ok(row)
        })
        .collect::<Result<Vec<Value>, String>>()?;
    write_lines(&path, rows.iter().map(Value::to_string))?;
    for (name, mode) in judged {
        judge::update(&golden, &texts, name, mode)?;
    }
    println!("golden: rewrote {} texts and {} requests in {}", texts.len(), rows.len(), golden.dir.display());
    Ok(())
}

/// The engine's spans for every text of the corpus.
fn analyze(r: &Redactor, texts: &[corpus::Entry]) -> Result<BTreeMap<Key, Spans>, String> {
    let refs: Vec<&str> = texts.iter().map(|t| t.2.as_str()).collect();
    let mut out = BTreeMap::new();
    for ((set, i, _), found) in texts.iter().zip(r.analyze_batch(&refs)) {
        let found = found.map_err(|e| format!("{set} #{i}: {e}"))?;
        out.insert((set.clone(), *i), spans_of(&found.matches));
    }
    Ok(out)
}

/// The spans of an analysis, by (start, end, type).
fn spans_of(matches: &[Match]) -> Spans {
    matches.iter().map(|m| ((m.start, m.end, m.kind.clone()), (m.value.clone(), m.reason.to_string()))).collect()
}

/// The `"spans"` of a line of a span file: `[[start, end, type, value, reason], ...]`.
fn spans_json(spans: &Spans) -> Vec<Value> {
    spans.iter().map(|((s, e, t), (v, r))| json!([s, e, t, v, r])).collect()
}

/// Reads the `"spans"` of a line of a span file; `bad` is the error of a malformed line.
fn parse_spans(spans: &Value, bad: impl Fn() -> String) -> Result<Spans, String> {
    let mut out = Spans::new();
    for s in spans.as_array().ok_or_else(&bad)? {
        let n = |k: usize| s[k].as_u64().and_then(|x| usize::try_from(x).ok()).ok_or_else(&bad);
        let t = |k: usize| s[k].as_str().map(str::to_owned).ok_or_else(&bad);
        out.insert((n(0)?, n(1)?, t(2)?), (t(3)?, t(4)?));
    }
    Ok(out)
}

/// One line of a span file.
fn span_line(set: &str, i: usize, spans: &Spans) -> String {
    json!({"set": set, "i": i, "spans": spans_json(spans)}).to_string()
}

fn read_lines(path: &Path) -> Result<Vec<Value>, String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let f = std::fs::File::open(path).map_err(|e| err(&e))?;
    std::io::BufReader::new(f)
        .lines()
        .map(|line| serde_json::from_str(&line.map_err(|e| err(&e))?).map_err(|e| err(&e)))
        .collect()
}

fn write_lines(path: &Path, lines: impl IntoIterator<Item = String>) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| err(&e))?);
    for line in lines {
        writeln!(out, "{line}").map_err(|e| err(&e))?;
    }
    out.flush().map_err(|e| err(&e))
}

/// The spans of a span file, by text.
fn read_spans(path: &Path) -> Result<BTreeMap<Key, Spans>, String> {
    let bad = || format!("{}: expected {{\"set\", \"i\", \"spans\"}} lines", path.display());
    let mut out = BTreeMap::new();
    for row in read_lines(path)? {
        let key = (row["set"].as_str().ok_or_else(bad)?.to_owned(), row["i"].as_u64().ok_or_else(bad)?);
        let key = (key.0, usize::try_from(key.1).map_err(|_| bad())?);
        out.insert(key, parse_spans(&row["spans"], bad)?);
    }
    Ok(out)
}

/// Counts per type: agreeing spans, spans on one side only, and value or reason differences.
#[derive(Default)]
struct TypeCounts {
    both: usize,
    golden_only: usize,
    engine_only: usize,
    changed: usize,
}

/// Agreement of two span dumps, by type, by set and by class of difference.
#[derive(Default)]
struct SpanReport {
    texts: usize,
    both: usize,
    per_type: BTreeMap<String, TypeCounts>,
    classes: BTreeMap<String, usize>,
    by_set: BTreeMap<String, (usize, usize)>,
}

impl SpanReport {
    fn compare(golden: &BTreeMap<Key, Spans>, engine: &BTreeMap<Key, Spans>) -> Result<SpanReport, String> {
        if golden.len() != engine.len() || golden.keys().zip(engine.keys()).any(|(a, b)| a != b) {
            return Err("the golden file and the corpus cover different texts (same corpus files, in order?)".into());
        }
        let mut report = SpanReport { texts: golden.len(), ..SpanReport::default() };
        for (key, want) in golden {
            let got = &engine[key];
            for (span, info) in want {
                match got.get(span) {
                    Some(other) if other == info => report.agree(&key.0, &span.2),
                    Some(other) => {
                        let class = if other.0 == info.0 { "reason" } else { "value" };
                        report.differ(&key.0, &span.2, class, |c| c.changed += 1);
                    }
                    None => {
                        let class = classify("golden_only", span, got);
                        report.differ(&key.0, &span.2, &class, |c| c.golden_only += 1);
                    }
                }
            }
            for span in got.keys().filter(|s| !want.contains_key(*s)) {
                let class = classify("engine_only", span, want);
                report.differ(&key.0, &span.2, &class, |c| c.engine_only += 1);
            }
        }
        Ok(report)
    }

    fn agree(&mut self, set: &str, kind: &str) {
        self.both += 1;
        self.per_type.entry(kind.to_owned()).or_default().both += 1;
        self.by_set.entry(set.to_owned()).or_default().0 += 1;
    }

    fn differ(&mut self, set: &str, kind: &str, class: &str, count: impl FnOnce(&mut TypeCounts)) {
        count(self.per_type.entry(kind.to_owned()).or_default());
        *self.classes.entry(format!("{kind} {class}")).or_default() += 1;
        self.by_set.entry(set.to_owned()).or_default().1 += 1;
    }

    fn differences(&self) -> usize {
        self.classes.values().sum()
    }

    fn print(&self) {
        let total = self.both + self.differences();
        println!(
            "exact agreement, every type (span, type, value, reason): {}/{total} = {}  (texts {}, types {})",
            self.both,
            percent(self.both, total),
            self.texts,
            self.per_type.len()
        );
        for (set, (both, diff)) in &self.by_set {
            println!("  {set}: both {both} diff {diff}");
        }
        println!("\nper type: both / golden_only / engine_only / value or reason");
        for (kind, c) in &self.per_type {
            println!("  {kind:24} {:6} {:5} {:5} {:5}", c.both, c.golden_only, c.engine_only, c.changed);
        }
        print_classes(&self.classes);
    }
}

/// The class of a span present on `side` only, given the other side's spans of the same text.
fn classify(side: &str, span: &SpanKey, other: &Spans) -> String {
    if let Some((same, _)) = other.iter().find(|((s, e, _), _)| (*s, *e) == (span.0, span.1)) {
        return format!("{side}/type:{}", same.2);
    }
    let overlaps = other.keys().any(|(s, e, _)| *s < span.1 && span.0 < *e);
    format!("{side}/{}", if overlaps { "overlap" } else { "missing" })
}

fn print_classes(classes: &BTreeMap<String, usize>) {
    println!("\ndiff classes:");
    let mut sorted: Vec<_> = classes.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    for (class, n) in sorted {
        println!("  {n:5}  {class}");
    }
}

#[allow(clippy::cast_precision_loss, reason = "a percentage of counts far below 2^52")]
fn percent(part: usize, total: usize) -> String {
    format!("{:.2}%", 100.0 * part as f64 / total.max(1) as f64)
}

/// The redacted messages, findings and placeholder table of one chat request.
fn redact_request(r: &Redactor, request: &Value) -> Result<Value, String> {
    let out = r.redact_messages_json(&request.to_string()).map_err(|e| e.to_string())?;
    let out: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(json!({"messages": out["messages"], "findings": out["findings"], "placeholders": out["placeholders"]}))
}

/// A finding: (message, content part), start, end and the type of its placeholder.
type Finding = ((u64, Option<u64>), u64, u64, String);

/// The findings of a redaction, counted (a request may find the same span twice through two placeholders).
fn findings(out: &Value) -> HashMap<Finding, usize> {
    let mut counts = HashMap::new();
    for f in out["findings"].as_array().into_iter().flatten() {
        let placeholder = f["placeholder"].as_str().unwrap_or_default();
        let kind = out["placeholders"][placeholder]["type"].as_str().unwrap_or_default().to_owned();
        let at = (f["message"].as_u64().unwrap_or(u64::MAX), f["part"].as_u64());
        let key = (at, f["start"].as_u64().unwrap_or(0), f["end"].as_u64().unwrap_or(0), kind);
        *counts.entry(key).or_default() += 1;
    }
    counts
}

/// The placeholder table of a redaction: placeholder -> (type, value).
fn table(out: &Value) -> BTreeMap<String, (Value, Value)> {
    out["placeholders"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(ph, e)| (ph.clone(), (e["type"].clone(), e["value"].clone())))
        .collect()
}

/// Agreement of the chat-request redactions with the golden ones.
#[derive(Default)]
struct MessageReport {
    requests: usize,
    shapes: BTreeMap<String, (usize, usize, usize)>,
    both: usize,
    per_type: BTreeMap<String, TypeCounts>,
    classes: BTreeMap<String, usize>,
    tables_agree: usize,
    identical: usize,
}

/// One request's comparison: agreeing findings and the findings of one side only, by type.
struct RequestDiff {
    shape: String,
    both: Vec<(String, usize)>,
    one_side: Vec<(&'static str, String, String, usize)>,
    table_agrees: bool,
    identical: bool,
}

impl MessageReport {
    fn compare(r: &Redactor, requests: &[Value]) -> Result<MessageReport, String> {
        let diffs = requests.par_iter().map(|rec| compare_request(r, rec)).collect::<Result<Vec<_>, String>>()?;
        let mut report = MessageReport { requests: diffs.len(), ..MessageReport::default() };
        for d in diffs {
            let shape = report.shapes.entry(d.shape).or_default();
            shape.0 += 1;
            for (kind, n) in d.both {
                shape.1 += n;
                report.both += n;
                report.per_type.entry(kind).or_default().both += n;
            }
            for (side, kind, class, n) in d.one_side {
                shape.2 += n;
                let counts = report.per_type.entry(kind.clone()).or_default();
                if side == "engine_only" {
                    counts.engine_only += n;
                } else {
                    counts.golden_only += n;
                }
                *report.classes.entry(format!("{kind} {class}")).or_default() += n;
            }
            report.tables_agree += usize::from(d.table_agrees);
            report.identical += usize::from(d.identical);
        }
        Ok(report)
    }

    fn differences(&self) -> usize {
        self.classes.values().sum()
    }

    fn agrees(&self) -> bool {
        self.differences() == 0 && self.tables_agree == self.requests && self.identical == self.requests
    }

    fn summary(&self) -> String {
        format!(
            "{} finding differences, {} placeholder tables and {} redacted requests differ",
            self.differences(),
            self.requests - self.tables_agree,
            self.requests - self.identical
        )
    }

    fn print(&self) {
        let shapes: Vec<String> = self.shapes.iter().map(|(s, c)| format!("{s} {}", c.0)).collect();
        println!("chat requests: {}  ({})", self.requests, shapes.join(", "));
        let total = self.both + self.differences();
        println!("exact finding agreement, every type: {}/{total} = {}", self.both, percent(self.both, total));
        for (shape, (_, both, diff)) in &self.shapes {
            println!("  {shape}: both {both} diff {diff}");
        }
        println!("placeholder tables identical: {}/{}", self.tables_agree, self.requests);
        println!("redacted messages identical: {}/{}", self.identical, self.requests);
        println!("\nper type: both / golden_only / engine_only");
        for (kind, c) in &self.per_type {
            println!("  {kind:24} {:6} {:5} {:5}", c.both, c.golden_only, c.engine_only);
        }
        print_classes(&self.classes);
    }
}

fn compare_request(r: &Redactor, rec: &Value) -> Result<RequestDiff, String> {
    let want = &rec["out"];
    let got = redact_request(r, &rec["req"])?;
    let (w, g) = (findings(want), findings(&got));
    let mut both = vec![];
    let mut one_side = vec![];
    for (f, &n) in &w {
        let shared = n.min(g.get(f).copied().unwrap_or(0));
        if shared > 0 {
            both.push((f.3.clone(), shared));
        }
        if n > shared {
            one_side.push(("golden_only", f.3.clone(), classify_finding("golden_only", f, &g), n - shared));
        }
    }
    for (f, &n) in &g {
        let extra = n.saturating_sub(w.get(f).copied().unwrap_or(0));
        if extra > 0 {
            one_side.push(("engine_only", f.3.clone(), classify_finding("engine_only", f, &w), extra));
        }
    }
    Ok(RequestDiff {
        shape: rec["shape"].as_str().unwrap_or_default().to_owned(),
        both,
        one_side,
        table_agrees: table(want) == table(&got),
        identical: want["messages"] == got["messages"],
    })
}

/// The class of a finding present on `side` only, given the other side's findings.
fn classify_finding(side: &str, f: &Finding, other: &HashMap<Finding, usize>) -> String {
    if let Some(same) = other.keys().find(|o| (o.0, o.1, o.2) == (f.0, f.1, f.2)) {
        return format!("{side}/type:{}", same.3);
    }
    let overlaps = other.keys().any(|o| o.0 == f.0 && o.1 < f.2 && f.1 < o.2);
    format!("{side}/{}", if overlaps { "overlap" } else { "missing" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(rows: &[(usize, usize, &str, &str)]) -> Spans {
        rows.iter().map(|&(s, e, t, v)| ((s, e, t.to_owned()), (v.to_owned(), "rule".to_owned()))).collect()
    }

    #[test]
    fn differences_are_classified_by_type() {
        let key = ("set".to_owned(), 0);
        let golden = BTreeMap::from([(key.clone(), spans(&[(0, 4, "A", "abcd"), (10, 14, "B", "wxyz")]))]);
        let engine = BTreeMap::from([(key, spans(&[(0, 4, "C", "abcd"), (12, 16, "B", "yz01"), (20, 22, "D", "no")]))]);
        let report = SpanReport::compare(&golden, &engine).unwrap();
        assert_eq!(report.both, 0);
        let classes: Vec<&str> = report.classes.keys().map(String::as_str).collect();
        assert_eq!(
            classes,
            [
                "A golden_only/type:C",
                "B engine_only/overlap",
                "B golden_only/overlap",
                "C engine_only/type:A",
                "D engine_only/missing"
            ]
        );
    }

    #[test]
    fn a_changed_value_is_one_difference() {
        let key = ("set".to_owned(), 0);
        let golden = BTreeMap::from([(key.clone(), spans(&[(0, 4, "A", "abcd")]))]);
        let engine = BTreeMap::from([(key, spans(&[(0, 4, "A", "abce")]))]);
        let report = SpanReport::compare(&golden, &engine).unwrap();
        assert_eq!((report.differences(), report.per_type["A"].changed), (1, 1));
    }

    #[test]
    fn dumps_of_different_texts_are_refused() {
        let golden = BTreeMap::from([(("a".to_owned(), 0), Spans::new())]);
        let engine = BTreeMap::from([(("b".to_owned(), 0), Spans::new())]);
        assert!(SpanReport::compare(&golden, &engine).is_err());
    }
}
