//! `Redactor::redact_messages_json` on arbitrary UTF-8, both as a whole request and placed in a request's string
//! content, a content part and a tool call: no panic, valid JSON, the documented pass-through of every field but the
//! texts, and findings inside the texts they name.
#![no_main]

use libfuzzer_sys::fuzz_target;
use openanonymizer_core::{Date, Redactor};
use serde_json::{json, Value};
use std::sync::LazyLock;

static REDACTOR: LazyLock<Redactor> =
    LazyLock::new(|| Redactor::builder().today(Date::new(2026, 1, 15).expect("a calendar date")).build());

fuzz_target!(|text: &str| {
    let r = &*REDACTOR;
    // the input as a request of its own: an error, or one redacted message per message
    if let Ok(out) = r.redact_messages_json(text) {
        let out: Value = serde_json::from_str(&out).expect("valid JSON");
        let req: Value = serde_json::from_str(text).expect("a request the engine accepted is JSON");
        assert_eq!(out["messages"].as_array().map(Vec::len), req.as_array().map(Vec::len));
    }

    let req = json!([
        {"role": "user", "content": text},
        {"role": "user", "content": [{"type": "text", "text": text}, {"type": "image_url", "image_url": {"url": text}}]},
        {"role": "assistant", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "f", "arguments": text}}]},
    ]);
    let out = r.redact_messages_json(&req.to_string()).expect("fuzz inputs are far below the size limit");
    let out: Value = serde_json::from_str(&out).expect("valid JSON");
    assert_eq!(out["texts"], 2, "the string content and the text part");
    assert_eq!(out["messages"][1]["content"][1], req[1]["content"][1], "a part without text passes through");
    assert_eq!(out["messages"][2], req[2], "a message without content passes through");
    for f in out["findings"].as_array().expect("findings") {
        assert!(f["message"].as_u64().is_some_and(|m| m < 2), "{f}");
        let (a, b) = (f["byte_start"].as_u64().unwrap() as usize, f["byte_end"].as_u64().unwrap() as usize);
        assert!(a < b && b <= text.len() && text.is_char_boundary(a) && text.is_char_boundary(b), "{f}");
    }
});
