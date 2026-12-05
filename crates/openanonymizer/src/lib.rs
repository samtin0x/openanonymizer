//! OpenAnonymizer: rules-first PII detection and redaction.
//!
//! This is the public Rust API. It re-exports the stable surface of [`openanonymizer_core`]; the internal
//! modules of the engine (rule matching, cue tables, detectors) stay in the core crate.
//!
//! ```
//! use openanonymizer::Redactor;
//!
//! let r = Redactor::new();
//! let out = r.redact("Write to ana.example@example.org")?;
//! assert_eq!(out.text, "Write to <EMAIL_1>");
//! assert_eq!(out.matches[0].kind, "EMAIL");
//! # Ok::<(), openanonymizer::Error>(())
//! ```
//!
//! A [`Redactor`] is immutable, `Send + Sync` and cheap to clone: build one and share it. Options other than the
//! defaults go through [`Redactor::builder`].
//!
//! # Offsets
//!
//! Offsets in [`Match`] are Unicode **code points** (`char`s), not byte offsets: slice a `&str` with
//! `s.char_indices()` or use [`Redactor::redact_text_json`], which also reports UTF-8 byte offsets and is the
//! format every language binding returns, byte for byte.
//!
//! # Placeholders
//!
//! [`Redactor::redact`] numbers placeholders from 1 per type (`<EMAIL_1>`, `<EMAIL_2>`, ...). Pass the same
//! [`Mapping`] to [`Redactor::redact_with`] to keep one value's placeholder stable across texts:
//!
//! ```
//! use openanonymizer::{Mapping, Redactor};
//!
//! let r = Redactor::new();
//! let mut m = Mapping::new();
//! assert_eq!(r.redact_with("To ana.example@example.org", &mut m)?.text, "To <EMAIL_1>");
//! assert_eq!(r.redact_with("Cc ana.example@example.org", &mut m)?.text, "Cc <EMAIL_1>");
//! assert_eq!(m.len(), 1);
//! # Ok::<(), openanonymizer::Error>(())
//! ```
//!
//! With [`RedactorBuilder::placeholder_key`] each placeholder is instead `<TYPE_hex>`, a truncated HMAC-SHA256 of the
//! type and value under the key, so a value keeps its placeholder across calls, files and machines without sharing a
//! mapping. Anyone holding the key can test a guessed value against a placeholder: `docs/security.md` in the
//! repository has the trade-offs.
//!
//! ```
//! use openanonymizer::Redactor;
//!
//! let r = Redactor::builder().placeholder_key(b"a synthetic key").build();
//! assert_eq!(r.redact("To ana.example@example.org")?.text, "To <EMAIL_40c178ec7a9f>");
//! # Ok::<(), openanonymizer::Error>(())
//! ```
//!
//! # Surrogates
//!
//! [`Replace::Surrogate`] replaces values by fakes of the same type, country and layout instead: a Spanish mobile
//! stays a Spanish mobile, written the same way. [`SurrogateProfile::Invalid`] (the default) makes them
//! deliberately invalid; [`SurrogateProfile::Valid`] makes them valid. Types without a surrogate rule (names,
//! addresses, special categories) keep a placeholder. [`Redactor::redact_release_json`] gives a result without
//! the original values, with the [`Mapping`] apart, and [`Manifest`] a values-free record of the run.
//! `docs/surrogates.md` in the repository has the per-type rules.
//!
//! ```
//! use openanonymizer::{Redactor, Replace};
//!
//! let r = Redactor::builder().replace(Replace::Surrogate).placeholder_key(b"a synthetic surrogate key").build();
//! let out = r.redact("Llámame al +34 612 345 678")?;
//! assert!(out.text.starts_with("Llámame al +34 ") && !out.text.contains("612 345 678"));
//! # Ok::<(), openanonymizer::Error>(())
//! ```
//!
//! # Errors and limits
//!
//! Every call that analyses text returns a `Result`. An input longer than
//! [`RedactorBuilder::max_input_bytes`] (default [`DEFAULT_MAX_INPUT_BYTES`], 10 MiB) fails with
//! [`Error::InputTooLarge`] before any work is done.
//!
//! A few rules run on a backtracking engine with a step limit per run. When a run reaches it, the text may hold
//! personal data the call did not find, so the result says so ([`Analysis::complete`], [`Redaction::complete`],
//! `"complete"` in the JSON) and [`RedactorBuilder::on_limit`] decides what the call returns: by default
//! ([`LimitPolicy::Mask`]) the whole text is replaced by one `<UNSCANNED_1>` placeholder. `docs/security.md` in the
//! repository describes the limits and the failure modes.
//!
//! # Start-up cost
//!
//! Patterns compile lazily on first use, into process-global caches shared by every `Redactor`. A long-running
//! service should call [`Redactor::warm_up`] (a few seconds) or [`Redactor::try_warm_up`] (which also checks every
//! pattern and returns an [`Error`] instead of panicking) once at start-up.
//!
//! # Features
//!
//! - `parallel` (default): [`Redactor::analyze_batch`] and [`Redactor::redact_batch_json`] use all cores (the
//!   global rayon pool; run them inside `pool.install(..)` for a pool of your own). Disable it for `wasm32` targets
//!   or single-threaded embedders.
//! - `tracing`: a `tracing` span per pipeline stage (target `openanonymizer`), for any subscriber. Off by default.
//!
//! # Observability
//!
//! [`Redactor::analyze_with_stats`] returns the matches plus an [`observe::Stats`] record of that call (time and calls
//! per stage, candidate counts, matches per type), and [`observe::compile_stats`] the regex compile time per pattern
//! family since start-up. Calls without stats pay almost nothing for this:
//!
//! ```
//! use openanonymizer::Redactor;
//!
//! let (found, stats) = Redactor::new().analyze_with_stats("Mi DNI es 12345678Z")?;
//! assert_eq!(stats.matches["ES_DNI"], found.matches.len() as u64);
//! # Ok::<(), openanonymizer::Error>(())
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub use openanonymizer_core::{
    Analysis, ChatRedaction, Date, Error, Finding, LimitPolicy, Manifest, Mapping, MappingEntry, Match, Message,
    Reason, Redaction, Redactor, RedactorBuilder, Replace, SurrogateProfile, DEFAULT_MAX_INPUT_BYTES,
    DEFAULT_PLACEHOLDER_LENGTH, MIN_SURROGATE_KEY_BYTES, PLACEHOLDER_LENGTHS, SURROGATE_VERSION, UNSCANNED,
};

pub use openanonymizer_core::observe;

#[cfg(not(target_arch = "wasm32"))]
pub use openanonymizer_core::today_utc;

/// The version of this crate (and of the engine it wraps).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
