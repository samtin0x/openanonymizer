//! The sample texts of the bindings smoke test: the core's JSON must not drift without a deliberate update of
//! `bindings/smoke/expected.jsonl` (regenerate with `openanonymizer json bindings/smoke/texts.json`) and of the
//! keyed variant `bindings/smoke/expected_keyed.jsonl` (`openanonymizer json --placeholder-key-file
//! bindings/smoke/placeholder.key bindings/smoke/texts.json`), and of the surrogate variant
//! `bindings/smoke/expected_surrogate.jsonl` (the same with `--replace surrogate --with-originals`). The surrogate
//! release, mapping, manifest and chat result of `bindings/smoke/expected_release_surrogate.jsonl` come from any
//! binding's smoke script in its `release` mode (`python bindings/python/tests/smoke.py bindings/smoke/texts.json
//! bindings/smoke/placeholder.key release bindings/smoke/messages.json`).
use openanonymizer_core::{Mapping, Redactor, Replace};

const SMOKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bindings/smoke");

/// Each smoke text against its line of the expected file `expected`.
fn check_smoke(r: &Redactor, expected: &str) {
    let texts: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(format!("{SMOKE}/texts.json")).unwrap()).unwrap();
    let expected = std::fs::read_to_string(format!("{SMOKE}/{expected}")).unwrap();
    let expected: Vec<&str> = expected.lines().collect();
    assert_eq!(texts.len(), expected.len(), "texts.json and the expected file differ in length");
    for (t, want) in texts.iter().zip(expected) {
        assert_eq!(r.redact_text_json(t).unwrap(), want, "text: {t}");
    }
}

#[test]
fn smoke_texts_match_the_expected_json() {
    check_smoke(&Redactor::new(), "expected.jsonl");
}

#[test]
fn smoke_texts_match_the_keyed_expected_json() {
    let key = std::fs::read(format!("{SMOKE}/placeholder.key")).unwrap();
    check_smoke(&Redactor::builder().placeholder_key(key).build(), "expected_keyed.jsonl");
}

#[test]
fn smoke_texts_match_the_surrogate_expected_json() {
    let key = std::fs::read(format!("{SMOKE}/placeholder.key")).unwrap();
    check_smoke(
        &Redactor::builder().placeholder_key(key).replace(Replace::Surrogate).build(),
        "expected_surrogate.jsonl",
    );
}

#[test]
fn smoke_texts_match_the_release_expected_json() {
    let key = std::fs::read(format!("{SMOKE}/placeholder.key")).unwrap();
    let r = Redactor::builder().placeholder_key(key).replace(Replace::Surrogate).build();
    let texts: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string(format!("{SMOKE}/texts.json")).unwrap()).unwrap();
    let mut lines = vec![];
    let mut releases = vec![];
    for t in &texts {
        let mut mapping = Mapping::new();
        let release = r.redact_release_json(t, &mut mapping).unwrap();
        lines.extend([release.clone(), mapping.to_json()]);
        releases.push(release);
    }
    lines.push(r.manifest_json(&releases).unwrap());
    let request = std::fs::read_to_string(format!("{SMOKE}/messages.json")).unwrap();
    lines.push(r.redact_messages_json(&request).unwrap());
    let expected = std::fs::read_to_string(format!("{SMOKE}/expected_release_surrogate.jsonl")).unwrap();
    let expected: Vec<&str> = expected.lines().collect();
    assert_eq!(lines.len(), expected.len());
    for (got, want) in lines.iter().zip(expected) {
        assert_eq!(got, want);
    }
}

#[test]
fn placeholders_are_stable_per_value() {
    let r = Redactor::new();
    let out = r.redact("a@example.com, b@example.com, a@example.com").unwrap();
    assert_eq!(out.text, "<EMAIL_1>, <EMAIL_2>, <EMAIL_1>");
    assert_eq!(out.matches.len(), 3);
}

#[test]
fn shared_across_threads() {
    let r = std::sync::Arc::new(Redactor::new());
    let hs: Vec<_> = (0..4)
        .map(|_| {
            let r = r.clone();
            std::thread::spawn(move || r.redact_text_json("Mi DNI es 12345678Z").unwrap())
        })
        .collect();
    let outs: Vec<String> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(outs.windows(2).all(|w| w[0] == w[1]));
    assert!(outs[0].contains("ES_DNI"));
}
