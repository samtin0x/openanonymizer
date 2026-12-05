//! Surrogate mode over a sequence of arbitrary texts sharing one `Mapping`: no surrogate equals its original or
//! another surrogate, and every surrogate maps back to its value.
#![no_main]

use libfuzzer_sys::fuzz_target;
use openanonymizer_core::{Date, Mapping, Redactor, Replace, SurrogateProfile};
use std::collections::HashSet;
use std::sync::LazyLock;

fn redactor(profile: SurrogateProfile) -> Redactor {
    Redactor::builder()
        .today(Date::new(2026, 1, 15).expect("a calendar date"))
        .replace(Replace::Surrogate)
        .surrogate_profile(profile)
        .placeholder_key(b"a synthetic fuzz key")
        .build()
}

static INVALID: LazyLock<Redactor> = LazyLock::new(|| redactor(SurrogateProfile::Invalid));
static VALID: LazyLock<Redactor> = LazyLock::new(|| redactor(SurrogateProfile::Valid));

fuzz_target!(|input: (bool, Vec<String>)| {
    let (valid, texts) = input;
    let r = if valid { &*VALID } else { &*INVALID };
    let mut map = Mapping::new();
    for t in texts.iter().take(8) {
        let out = r.redact_with(t, &mut map).expect("fuzz inputs are far below the size limit");
        assert_eq!(out.matches.len(), out.replacements.len());
    }
    let mut surrogates = HashSet::new();
    for e in map.iter().filter(|e| e.surrogate && e.kind != "DATE_OF_BIRTH" && e.kind != "QUASI_AGE") {
        assert_ne!(e.placeholder, e.value, "a surrogate equals its original");
        assert!(surrogates.insert(e.placeholder), "two values share a surrogate");
        assert_eq!(map.value_of(e.placeholder), Some(e.value));
    }
});
