//! Property tests of the engine's output contract on generated text: offsets are in-bounds code points that never
//! split a character, spans are sorted and disjoint, the JSON's byte offsets agree with its code-point offsets, the
//! redacted text is the input with each span replaced, results do not depend on call order or threads, and a keyed
//! placeholder depends only on the key, the type and the value.
//!
//! Inputs mix arbitrary Unicode with fragments that trigger the finders (synthetic values with computed check
//! digits, labels, separators, zero-width and fullwidth characters), so the matching paths are exercised, not only
//! the "nothing found" path.
use openanonymizer_core::text::views::ascii_digits;
use openanonymizer_core::{Date, Match, Redactor};
use proptest::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// Pieces the generated texts are made of (all synthetic).
const FRAGMENTS: &[&str] = &[
    "DNI ",
    "48213067F",
    "4821 3067 F",
    "48213O67F",
    "Y3150792J",
    "IBAN ",
    "DE43 3702 0500 0009 7385 46",
    "de43370205000009738547",
    "card ",
    "4917 7320 5146 1285",
    "4917732051461286",
    "BSN 318764520",
    "PESEL 87021403683",
    "ID number ",
    "8372 9104 7731",
    "ana.example@example.org",
    "api_key = ",
    "Zq8rT2mWx9LkP4vN7bYc3HdJ6sFgR1aE",
    "password: Tr0ub4dor&3xyz",
    "four eight two one three zero six seven F",
    "one two three",
    "\u{ff14}\u{ff18}\u{ff12}\u{ff11}",
    "\u{664}\u{668}\u{662}",
    "\u{200b}",
    "\n",
    " ",
    "-",
    ": ",
    "caf\u{e9} ",
    "\u{65e5}\u{672c}\u{8a9e}",
    "\u{1f600}",
    "e\u{301}",
    "\u{41f}\u{430}\u{441}\u{43f}\u{43e}\u{440}\u{442} ",
];

fn texts() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => proptest::sample::select(FRAGMENTS).prop_map(str::to_owned),
        1 => "\\PC{0,12}",
        1 => "[0-9 .\\-]{1,16}",
    ];
    proptest::collection::vec(piece, 0..12).prop_map(|v| v.concat())
}

fn redactor() -> Redactor {
    Redactor::builder().today(Date::new(2026, 1, 15).unwrap()).build()
}

fn check_matches(text: &str, ms: &[Match]) -> Result<(), TestCaseError> {
    let n = text.chars().count();
    for m in ms {
        prop_assert!(m.start < m.end && m.end <= n, "{m:?} out of bounds (len {n})");
        prop_assert!(!m.value.is_empty() && !m.kind.is_empty(), "{m:?}");
    }
    for w in ms.windows(2) {
        prop_assert!(w[0].end <= w[1].start, "{:?} overlaps or precedes {:?}", w[0], w[1]);
    }
    Ok(())
}

fn check_json(text: &str, json: &str) -> Result<(), TestCaseError> {
    let v: Value = serde_json::from_str(json).map_err(|e| TestCaseError::fail(format!("bad JSON: {e}")))?;
    let chars: Vec<char> = text.chars().collect();
    let mut rebuilt = String::new();
    let mut pos = 0;
    let mut by_value: HashMap<(String, String), String> = HashMap::new();
    let mut by_placeholder: HashMap<String, (String, String)> = HashMap::new();
    for m in v["matches"].as_array().unwrap() {
        let offset = |key: &str| usize::try_from(m[key].as_u64().unwrap()).unwrap();
        let (a, b) = (offset("start"), offset("end"));
        let (ba, bb) = (offset("byte_start"), offset("byte_end"));
        prop_assert!(text.is_char_boundary(ba) && text.is_char_boundary(bb), "byte offsets split a character");
        let span: String = chars[a..b].iter().collect();
        prop_assert_eq!(&text[ba..bb], span.as_str(), "byte and code-point offsets disagree");
        let kind = m["type"].as_str().unwrap().to_owned();
        let value = m["value"].as_str().unwrap().to_owned();
        let ph = m["placeholder"].as_str().unwrap().to_owned();
        prop_assert!(ph.starts_with(&format!("<{kind}_")) && ph.ends_with('>'), "{ph}");
        // one placeholder per (type, value) and one (type, value) per placeholder
        let seen = by_value.entry((kind.clone(), value.clone())).or_insert_with(|| ph.clone());
        prop_assert_eq!(&*seen, &ph);
        let seen = by_placeholder.entry(ph.clone()).or_insert_with(|| (kind.clone(), value.clone()));
        prop_assert_eq!(&*seen, &(kind.clone(), value.clone()));
        // these finders read the input with only other-script digits and fullwidth letters mapped to ASCII
        let plain = ascii_digits(&span);
        match kind.as_str() {
            "SECRET" | "SECRET_UNVERIFIED" => prop_assert_eq!(&value, &plain, "secrets keep the text"),
            "EMAIL" => prop_assert_eq!(&value, &plain.to_lowercase(), "e-mail values are lower-cased"),
            _ => {}
        }
        rebuilt.extend(&chars[pos..a]);
        rebuilt.push_str(&ph);
        pos = b;
    }
    rebuilt.extend(&chars[pos..]);
    prop_assert_eq!(v["text"].as_str().unwrap(), rebuilt.as_str(), "redacted text is not the spans replaced");
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 192, ..ProptestConfig::default() })]

    #[test]
    fn analyze_offsets_are_valid(text in texts()) {
        let ms = redactor().analyze(&text).unwrap().matches;
        check_matches(&text, &ms)?;
    }

    #[test]
    fn json_offsets_and_placeholders_are_consistent(text in texts()) {
        let r = redactor();
        let json = r.redact_text_json(&text).unwrap();
        check_json(&text, &json)?;
        // redact() and the JSON describe the same result
        let out = r.redact(&text).unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(v["text"].as_str().unwrap(), out.text.as_str());
        prop_assert_eq!(out.matches, r.analyze(&text).unwrap().matches);
    }

    #[test]
    fn arbitrary_unicode_is_handled(text in "\\PC{0,300}") {
        let r = redactor();
        check_matches(&text, &r.analyze(&text).unwrap().matches)?;
        check_json(&text, &r.redact_text_json(&text).unwrap())?;
    }

    #[test]
    fn analysis_is_deterministic(text in texts()) {
        let first = redactor().redact_text_json(&text);
        prop_assert_eq!(redactor().redact_text_json(&text), first.clone(), "a second call differs");
        prop_assert_eq!(redactor().clone().redact_text_json(&text), first, "a cloned redactor differs");
    }

    #[test]
    fn batch_equals_sequential(batch in proptest::collection::vec(texts(), 0..24)) {
        let r = redactor();
        let seq: Vec<_> = batch.iter().map(|t| r.analyze(t)).collect();
        prop_assert_eq!(r.analyze_batch(&batch), seq);
        let seq: Vec<_> = batch.iter().map(|t| r.redact_text_json(t)).collect();
        prop_assert_eq!(r.redact_batch_json(&batch), seq);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    /// One shared redactor on several threads gives every thread the single-threaded result.
    #[test]
    fn threads_agree_with_one_thread(batch in proptest::collection::vec(texts(), 1..16)) {
        let r = Arc::new(redactor());
        let want: Vec<String> = batch.iter().map(|t| r.redact_text_json(t).unwrap()).collect();
        let batch = Arc::new(batch);
        let handles: Vec<_> = (0..4)
            .map(|k| {
                let (r, batch) = (Arc::clone(&r), Arc::clone(&batch));
                // each thread walks the texts from a different offset, so the shared caches see interleaved calls
                std::thread::spawn(move || {
                    let n = batch.len();
                    let mut out = vec![String::new(); n];
                    for i in 0..n {
                        let j = (i + k * 3) % n;
                        out[j] = r.redact_text_json(&batch[j]).unwrap();
                    }
                    out
                })
            })
            .collect();
        for h in handles {
            prop_assert_eq!(h.join().unwrap(), want.clone());
        }
    }
}

/// Every (type, value) -> placeholder pair of a JSON result.
fn placeholders(json: &str) -> Vec<((String, String), String)> {
    let v: Value = serde_json::from_str(json).unwrap();
    v["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let s = |k: &str| m[k].as_str().unwrap().to_owned();
            ((s("type"), s("value")), s("placeholder"))
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Separate redactors built from the same key give a value the same placeholder in every call, whatever else
    /// the text holds: `<TYPE_hex>` with the configured number of hex digits.
    #[test]
    fn keyed_placeholders_are_stable_across_redactors(
        batch in proptest::collection::vec(texts(), 1..8),
        key in proptest::collection::vec(any::<u8>(), 1..48),
        digits in 8usize..=16,
    ) {
        let mut seen: HashMap<(String, String), String> = HashMap::new();
        for text in &batch {
            // a new redactor per text, from a copy of the key
            let r = redactor().to_builder().placeholder_key(key.clone()).placeholder_length(digits).build();
            for ((kind, value), placeholder) in placeholders(&r.redact_text_json(text).unwrap()) {
                let hex = placeholder.strip_prefix(&format!("<{kind}_")).and_then(|p| p.strip_suffix('>'));
                prop_assert!(
                    hex.is_some_and(|h| h.len() == digits && h.bytes().all(|b| b.is_ascii_hexdigit())),
                    "{placeholder}"
                );
                let first = seen.entry((kind, value)).or_insert_with(|| placeholder.clone());
                prop_assert_eq!(&*first, &placeholder);
            }
        }
    }
}
