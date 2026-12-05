//! The golden fixture of self-written synthetic texts (`tests/fixtures/golden`): the bindings smoke texts and
//! `synthetic.json`, with the matches expected in Fast mode, without and with the strict rule switches, and the
//! redaction of chat requests built from them. The expectations were recorded once and change only with a
//! deliberate change of behaviour
//! (`openanonymizer golden-update --dir crates/openanonymizer-core/tests/fixtures/golden`).
use openanonymizer_core::{Date, Redactor};
use serde_json::Value;
use std::path::{Path, PathBuf};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/golden");

fn read_json(path: &Path) -> Value {
    let raw = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn read_lines(name: &str) -> Vec<Value> {
    let path = Path::new(DIR).join(name);
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    raw.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The manifest's date and its texts, keyed (set, index) as the expectation files key them.
fn manifest() -> (Date, Vec<(String, u64, String)>) {
    let manifest = read_json(&Path::new(DIR).join("manifest.json"));
    let today: Date = manifest["today"].as_str().unwrap().parse().unwrap();
    let mut texts = vec![];
    for file in manifest["corpus"].as_array().unwrap() {
        let path: PathBuf = Path::new(DIR).join(file.as_str().unwrap());
        let set = path.file_stem().unwrap().to_string_lossy().into_owned();
        for (i, text) in (0u64..).zip(read_json(&path).as_array().unwrap()) {
            texts.push((set.clone(), i, text.as_str().unwrap().to_owned()));
        }
    }
    (today, texts)
}

fn check_spans(file: &str, strict: bool) {
    let (today, texts) = manifest();
    let expected = read_lines(file);
    assert_eq!(expected.len(), texts.len(), "{file}: one line per text");
    let r = Redactor::builder().strict(strict).today(today).build();
    for ((set, i, text), want) in texts.iter().zip(&expected) {
        assert_eq!((want["set"].as_str(), want["i"].as_u64()), (Some(set.as_str()), Some(*i)), "{file}: text order");
        let got: Vec<Value> = r
            .analyze(text)
            .unwrap()
            .matches
            .iter()
            .map(|m| serde_json::json!([m.start, m.end, m.kind, m.value, m.reason]))
            .collect();
        assert_eq!(&Value::Array(got), &want["spans"], "{file}: {set} #{i}: {text}");
    }
}

#[test]
fn fast_mode_matches_the_golden_spans() {
    check_spans("fast.jsonl", false);
}

#[test]
fn strict_rule_switches_match_the_golden_spans() {
    check_spans("strict.jsonl", true);
}

/// A finding without the fields the comparison leaves out (byte offsets).
fn finding(f: &Value) -> [Value; 5] {
    ["message", "part", "start", "end", "placeholder"].map(|k| f[k].clone())
}

#[test]
fn chat_requests_match_the_golden_redactions() {
    let (today, _) = manifest();
    let r = Redactor::builder().today(today).build();
    for rec in read_lines("messages.jsonl") {
        let (want, req) = (&rec["out"], &rec["req"]);
        let got: Value = serde_json::from_str(&r.redact_messages_json(&req.to_string()).unwrap()).unwrap();
        let key = format!("{} #{} ({})", rec["set"], rec["i"], rec["shape"]);
        assert_eq!(got["messages"], want["messages"], "{key}: redacted messages");
        assert_eq!(got["placeholders"], want["placeholders"], "{key}: placeholder table");
        let findings = |v: &Value| v["findings"].as_array().unwrap().iter().map(finding).collect::<Vec<_>>();
        assert_eq!(findings(&got), findings(want), "{key}: findings");
    }
}
