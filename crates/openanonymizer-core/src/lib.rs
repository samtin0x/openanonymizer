//! The OpenAnonymizer engine: a rules-first PII detector and redactor.
//!
//! Text is analysed in stages: normalised views of the input (`text`), context cues (`cues`), the detectors
//! (`detectors`) and overlap resolution with placeholder or surrogate assignment (`engine`, `surrogate`).
//! Patterns and word lists live in rule files compiled on first use (`rules`, `matching`). `docs/design.md` in
//! the repository describes the architecture.
//!
//! Most users want the `openanonymizer` facade crate, which re-exports [`Redactor`], [`Match`] and [`Mapping`].
//! The engine's internal modules are public only for the developer commands of `openanonymizer-cli` and the
//! integration tests: they are hidden from the documentation and are not a stable API. [`observe`] holds the per-stage statistics of
//! [`Redactor::analyze_with_stats`].
#![forbid(unsafe_code)]
#[doc(hidden)]
pub mod cues;
#[doc(hidden)]
pub mod detectors;
#[doc(hidden)]
pub mod engine;
pub mod judge;
#[doc(hidden)]
pub mod matching;
pub mod observe;
#[doc(hidden)]
pub mod rules;
#[doc(hidden)]
pub mod text;

mod date;
mod error;
mod surrogate;
mod util;

pub use date::Date;
pub use detectors::{Match, NamePart, NamePartKind, Reason};
pub use engine::{
    Analysis, ChatRedaction, Finding, LimitPolicy, Manifest, Mapping, MappingEntry, Message, Redaction, Redactor,
    RedactorBuilder, DEFAULT_MAX_INPUT_BYTES, DEFAULT_PLACEHOLDER_LENGTH, MIN_SURROGATE_KEY_BYTES, PLACEHOLDER_LENGTHS,
    UNSCANNED,
};
pub use error::Error;
pub use judge::ner::{NamesModel, NerThresholds, Tagger};
pub use judge::published::{cached_model, download_model, model_cache_dir};
pub use judge::{Mode, Scorer, JUDGE_DIR_ENV};
pub use surrogate::{Replace, SurrogateProfile, SURROGATE_VERSION};

// the pattern macros of `rules`, for the crate's own modules
pub(crate) use rules::{rule, rx};

/// Today's date in UTC, from the system clock. Not available on `wasm32-unknown-unknown`, which has no clock.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn today_utc() -> Date {
    Date::today_utc()
}
