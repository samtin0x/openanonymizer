//! `redact_with` over a sequence of arbitrary texts sharing one `Mapping`: a (type, value) pair keeps its
//! placeholder across texts, placeholders are numbered per type from 1 without gaps, and `value_of` inverts them.
#![no_main]

use libfuzzer_sys::fuzz_target;
use openanonymizer_core::{Date, Mapping, Redactor};
use std::collections::HashMap;
use std::sync::LazyLock;

static REDACTOR: LazyLock<Redactor> =
    LazyLock::new(|| Redactor::builder().today(Date::new(2026, 1, 15).expect("a calendar date")).build());

fuzz_target!(|texts: Vec<String>| {
    let mut map = Mapping::new();
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    for t in texts.iter().take(8) {
        let out = REDACTOR.redact_with(t, &mut map).expect("fuzz inputs are far below the size limit");
        for m in &out.matches {
            let entry = map.iter().find(|e| e.kind == m.kind && e.value == m.value).expect("mapped");
            let ph = seen.entry((m.kind.clone(), m.value.clone())).or_insert_with(|| entry.placeholder.to_owned());
            assert_eq!(ph, entry.placeholder, "a value changed its placeholder");
            assert!(out.text.contains(entry.placeholder));
        }
    }
    let mut per_kind: HashMap<&str, usize> = HashMap::new();
    for e in map.iter() {
        let n = per_kind.entry(e.kind).or_default();
        *n += 1;
        assert_eq!(e.placeholder, format!("<{}_{}>", e.kind, n));
        assert_eq!(map.value_of(e.placeholder), Some(e.value));
    }
});
