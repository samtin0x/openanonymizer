//! Observability: opt-in, and close to free when off (see `docs/observability.md`).
//!
//! - Per-call stats: [`Redactor::analyze_with_stats`](crate::Redactor::analyze_with_stats) returns the matches and a
//!   [`Stats`] record: time and calls per pipeline stage, candidate counts and matches per type. Collection is on for
//!   that call only, on the calling thread. Every other call pays one thread-local flag read per stage (about 20 per
//!   text).
//! - Regex compile time per pattern family since start-up ([`compile_stats`]): module rules, inline patterns, cue
//!   dispatch, registry layouts, secret rules, per-language cues and the lazily compiled variants. Compiles are rare,
//!   so they are always recorded.
//!
//! - Feature `tracing`: a `tracing` span per stage (target `openanonymizer`, span `stage`, field `name`), for any
//!   subscriber, e.g. a flame chart. Without the feature no span code is compiled in.
//!
//! WASM (wasm32-unknown-unknown) has no clock: stats there carry calls and counts, and every time is 0.
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
type Instant = std::time::Instant;
/// No clock on wasm32-unknown-unknown: a timer that measures nothing.
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
struct Instant;

#[cfg(not(target_arch = "wasm32"))]
fn now() -> Instant {
    Instant::now()
}
#[cfg(not(target_arch = "wasm32"))]
fn elapsed_ns(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX)
}
#[cfg(target_arch = "wasm32")]
fn now() -> Instant {
    Instant
}
#[cfg(target_arch = "wasm32")]
fn elapsed_ns(_: Instant) -> u64 {
    0
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static CUR: RefCell<Stats> = RefCell::new(Stats::default());
}

/// One pipeline stage: total time and number of calls within the analysed text (the views run the identifier
/// stages again, so a stage can be called more than once).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Stage {
    /// Total time in nanoseconds (0 without a clock).
    pub ns: u64,
    /// Number of calls.
    pub calls: u64,
}

/// The record of one [`Redactor::analyze_with_stats`](crate::Redactor::analyze_with_stats) call.
///
/// Serialises as `{"total_ns", "stages": {name: {"ns", "calls"}}, "counts": {name: n}, "matches": {type: n}}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Stats {
    /// Wall time of the whole call in nanoseconds (0 without a clock).
    pub total_ns: u64,
    /// Stage name to time and calls. Stages nest: `typed` includes `registry`, `ids` includes `typed`.
    pub stages: BTreeMap<&'static str, Stage>,
    /// Candidate counts: cue items, registry candidates, findings per detector before resolve, resolve in and out.
    pub counts: BTreeMap<&'static str, u64>,
    /// Final matches per entity type.
    pub matches: BTreeMap<String, u64>,
}

impl Stats {
    /// Add `other` to this record (to aggregate the stats of many calls). Sums saturate instead of overflowing,
    /// so a long-running aggregation never panics or wraps.
    pub fn merge(&mut self, other: &Stats) {
        self.total_ns = self.total_ns.saturating_add(other.total_ns);
        for (k, v) in &other.stages {
            let e = self.stages.entry(k).or_default();
            e.ns = e.ns.saturating_add(v.ns);
            e.calls = e.calls.saturating_add(v.calls);
        }
        for (k, v) in &other.counts {
            let e = self.counts.entry(k).or_default();
            *e = e.saturating_add(*v);
        }
        for (k, v) in &other.matches {
            let e = self.matches.entry(k.clone()).or_default();
            *e = e.saturating_add(*v);
        }
    }
}

/// Whether stats are being collected on this thread.
#[inline]
pub(crate) fn on() -> bool {
    ON.with(Cell::get)
}

/// A running stage timer, only when collection is on.
#[derive(Clone, Copy)]
pub(crate) struct Timer(Instant);

#[inline]
pub(crate) fn start() -> Option<Timer> {
    if on() {
        Some(Timer(now()))
    } else {
        None
    }
}

#[inline]
pub(crate) fn stop(name: &'static str, t: Option<Timer>) {
    if let Some(Timer(t)) = t {
        let ns = elapsed_ns(t);
        CUR.with(|s| {
            let mut s = s.borrow_mut();
            let e = s.stages.entry(name).or_default();
            e.ns += ns;
            e.calls += 1;
        });
    }
}

/// Add `n` to the count `name` when collection is on.
#[inline]
pub(crate) fn count(name: &'static str, n: usize) {
    if on() {
        CUR.with(|s| *s.borrow_mut().counts.entry(name).or_default() += n as u64);
    }
}

/// Puts back the collection state of the caller, also when the collected call panics.
struct Restore {
    was_on: bool,
    saved: Option<Stats>,
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = ON.try_with(|c| c.set(self.was_on));
        if let Some(s) = self.saved.take() {
            let _ = CUR.try_with(|c| *c.borrow_mut() = s);
        }
    }
}

/// Run `f` with collection on (this thread only), returning its result and the stats. Nests: an outer collection
/// resumes afterwards, without the inner call's numbers.
pub(crate) fn collect<R>(f: impl FnOnce() -> R) -> (R, Stats) {
    let restore = Restore {
        was_on: ON.with(|c| c.replace(true)),
        saved: Some(CUR.with(|s| std::mem::take(&mut *s.borrow_mut()))),
    };
    let t = now();
    let r = f();
    let total = elapsed_ns(t);
    let mut st = CUR.with(|s| std::mem::take(&mut *s.borrow_mut()));
    drop(restore);
    st.total_ns = total;
    (r, st)
}

/// A pipeline stage: timed when stats are on, a `tracing` span with feature `tracing`, nothing else otherwise.
macro_rules! stage {
    ($name:expr, $e:expr) => {{
        // only build a span when some subscriber enables TRACE (one atomic load otherwise)
        #[cfg(feature = "tracing")]
        let __span = ::tracing::level_enabled!(::tracing::Level::TRACE)
            .then(|| ::tracing::trace_span!(target: "openanonymizer", "stage", name = $name).entered());
        let __t = $crate::observe::start();
        let __r = $e;
        $crate::observe::stop($name, __t);
        __r
    }};
}
pub(crate) use stage;

// ---- regex compile time per family ----------------------------------------------------------------------------------
thread_local! {
    static FAMILY: Cell<&'static str> = const { Cell::new("other") };
}

/// Compiles of one family so far.
#[derive(Clone, Copy, Default)]
struct Totals {
    patterns: u64,
    ns: u64,
}

static COMPILE: Mutex<BTreeMap<&'static str, Totals>> = Mutex::new(BTreeMap::new());

/// Puts back the family of the enclosing compile, also when `f` panics.
struct FamilyGuard(&'static str);

impl Drop for FamilyGuard {
    fn drop(&mut self) {
        let _ = FAMILY.try_with(|c| c.set(self.0));
    }
}

/// Attribute the regex compiles inside `f` to `family`.
pub(crate) fn in_family<R>(family: &'static str, f: impl FnOnce() -> R) -> R {
    let _guard = FamilyGuard(FAMILY.with(|c| c.replace(family)));
    f()
}

/// The family that compiles on this thread are attributed to.
pub(crate) fn family() -> &'static str {
    FAMILY.with(Cell::get)
}

/// Time `f` (a compile) and add it to `family`.
pub(crate) fn timed_compile<R>(family: &'static str, f: impl FnOnce() -> R) -> R {
    let t = now();
    let r = f();
    let ns = elapsed_ns(t);
    if let Ok(mut m) = COMPILE.lock() {
        let e = m.entry(family).or_default();
        e.patterns = e.patterns.saturating_add(1);
        e.ns = e.ns.saturating_add(ns);
    }
    r
}

/// Regex compiles of one pattern family since start-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct CompileStat {
    /// The family: `module rules`, `inline`, `cue dispatch`, `registry layouts`, `secret rules`,
    /// `per-language cues`, `lazy variants` (full-match, anchored and prefilter variants compiled on first use) or
    /// `other`.
    pub family: &'static str,
    /// Number of compiles.
    pub patterns: u64,
    /// Total compile time in nanoseconds (0 without a clock), like every other time in this module.
    pub ns: u64,
}

/// Regex compile counts and time per family since start-up (process-wide), sorted by family name.
#[must_use]
pub fn compile_stats() -> Vec<CompileStat> {
    COMPILE
        .lock()
        .map(|m| m.iter().map(|(f, t)| CompileStat { family: f, patterns: t.patterns, ns: t.ns }).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_counts_and_restores() {
        let ((), st) = collect(|| {
            stage!("a", count("n", 2));
            stage!("a", count("n", 3));
        });
        assert_eq!(st.stages["a"].calls, 2);
        assert_eq!(st.counts["n"], 5);
        assert!(!on());
    }

    #[test]
    fn collect_nests() {
        let (inner, outer) = collect(|| {
            count("outer", 1);
            let ((), inner) = collect(|| count("inner", 1));
            count("outer", 1);
            inner
        });
        assert_eq!(inner.counts.get("outer"), None);
        assert_eq!(inner.counts["inner"], 1);
        assert_eq!(outer.counts.get("inner"), None);
        assert_eq!(outer.counts["outer"], 2);
    }

    #[test]
    fn collect_is_panic_safe() {
        let r = std::panic::catch_unwind(|| collect(|| -> () { panic!("boom") }));
        assert!(r.is_err());
        assert!(!on());
        count("after", 1); // not collected
        let ((), st) = collect(|| ());
        assert!(st.counts.is_empty());
    }

    /// With feature `tracing`, a subscriber that enables TRACE sees one `stage` span per stage call.
    #[cfg(feature = "tracing")]
    #[test]
    fn stages_are_tracing_spans() {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;
        use tracing::span::{Attributes, Id, Record};
        use tracing::{Event, Metadata};

        struct Count(Arc<AtomicU64>);
        impl tracing::Subscriber for Count {
            fn enabled(&self, _: &Metadata<'_>) -> bool {
                true
            }
            fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
                Some(tracing::level_filters::LevelFilter::TRACE)
            }
            fn new_span(&self, a: &Attributes<'_>) -> Id {
                if a.metadata().name() == "stage" && a.metadata().target() == "openanonymizer" {
                    self.0.fetch_add(1, Ordering::Relaxed);
                }
                Id::from_u64(1)
            }
            fn record(&self, _: &Id, _: &Record<'_>) {}
            fn record_follows_from(&self, _: &Id, _: &Id) {}
            fn event(&self, _: &Event<'_>) {}
            fn enter(&self, _: &Id) {}
            fn exit(&self, _: &Id) {}
        }

        let n = Arc::new(AtomicU64::new(0));
        tracing::subscriber::with_default(Count(n.clone()), || {
            stage!("a", ());
            stage!("b", ());
        });
        assert_eq!(n.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn family_is_restored_after_a_panic() {
        let r = std::panic::catch_unwind(|| in_family("x", || panic!("boom")));
        assert!(r.is_err());
        assert_eq!(family(), "other");
    }
}
