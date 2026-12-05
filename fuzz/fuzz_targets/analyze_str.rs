//! `Redactor::analyze` and `redact_text_json` on arbitrary UTF-8: no panic, and the output contract holds (in-bounds,
//! sorted, disjoint code-point spans; byte offsets on character boundaries that agree with them; the redacted text
//! is the input with each span replaced).
#![no_main]

use libfuzzer_sys::fuzz_target;
use openanonymizer_core::{Date, Redactor};
use std::sync::LazyLock;

static REDACTOR: LazyLock<Redactor> =
    LazyLock::new(|| Redactor::builder().today(Date::new(2026, 1, 15).expect("a calendar date")).build());

fuzz_target!(|text: &str| {
    let r = &*REDACTOR;
    let chars: Vec<char> = text.chars().collect();
    let ms = r.analyze(text).expect("fuzz inputs are far below the size limit").matches;
    for m in &ms {
        assert!(m.start < m.end && m.end <= chars.len(), "{m:?} out of bounds");
    }
    for w in ms.windows(2) {
        assert!(w[0].end <= w[1].start, "{:?} overlaps {:?}", w[0], w[1]);
    }

    let json: serde_json::Value = serde_json::from_str(&r.redact_text_json(text).expect("below the size limit")).expect("valid JSON");
    let matches = json["matches"].as_array().unwrap();
    assert_eq!(matches.len(), ms.len());
    let mut rebuilt = String::new();
    let mut pos = 0;
    for (j, m) in matches.iter().zip(&ms) {
        let (a, b) = (j["start"].as_u64().unwrap() as usize, j["end"].as_u64().unwrap() as usize);
        assert_eq!((a, b), (m.start, m.end));
        let (ba, bb) = (j["byte_start"].as_u64().unwrap() as usize, j["byte_end"].as_u64().unwrap() as usize);
        assert!(text.is_char_boundary(ba) && text.is_char_boundary(bb));
        assert_eq!(text[ba..bb].chars().count(), b - a);
        rebuilt.extend(&chars[pos..a]);
        rebuilt.push_str(j["placeholder"].as_str().unwrap());
        pos = b;
    }
    rebuilt.extend(&chars[pos..]);
    assert_eq!(json["text"].as_str().unwrap(), rebuilt);
});
