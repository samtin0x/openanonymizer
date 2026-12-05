//! `bench`, `profile`, `loop`, `stats` and `allocs`: latency, throughput, per-stage cost and allocations of the Rust
//! engine on a corpus.
// Timings and counts become f64 for the statistics: the counts are far below 2^52, and a quantile's index is
// clamped to the sample.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
use crate::corpus;
use openanonymizer_core::{Redactor, RedactorBuilder};
use std::path::PathBuf;

/// The `p` quantile (0 to 1) of `sorted`, ascending: the value at index `p * len`, clamped to the last one (the
/// default value of an empty sample).
pub(crate) fn quantile<T: Copy + Default>(sorted: &[T], p: f64) -> T {
    sorted.get(((p * sorted.len() as f64) as usize).min(sorted.len().saturating_sub(1))).copied().unwrap_or_default()
}

/// The number of matches in `text` (0 for an input the redactor refuses).
fn matches(r: &Redactor, text: &str) -> usize {
    r.analyze(text).map_or(0, |a| a.matches.len())
}

/// Milliseconds per text of one single-thread pass over `refs`.
fn pass_latencies(r: &Redactor, refs: &[&str]) -> Vec<f64> {
    refs.iter()
        .map(|t| {
            let a = std::time::Instant::now();
            let _ = r.analyze(t);
            a.elapsed().as_secs_f64() * 1000.0
        })
        .collect()
}

/// The quantiles, maximum, mean and total of per-text latencies, as JSON fields named `{prefix}p50_ms` and so on.
fn latency_summary(lat: &[f64], prefix: &str) -> serde_json::Map<String, serde_json::Value> {
    let total: f64 = lat.iter().sum();
    let mut sorted = lat.to_vec();
    sorted.sort_by(f64::total_cmp);
    let q = |p: f64| quantile(&sorted, p);
    let mut out = serde_json::Map::new();
    for (name, value) in [
        ("p50_ms", q(0.5)),
        ("p95_ms", q(0.95)),
        ("p99_ms", q(0.99)),
        ("max_ms", sorted[sorted.len() - 1]),
        ("mean_ms", total / lat.len() as f64),
        ("total_s", total / 1000.0),
    ] {
        out.insert(format!("{prefix}{name}"), serde_json::json!(value));
    }
    out
}

/// Per-text latency on one thread, of the first pass over the corpus (after `warm_up()`, or without it when `cold`)
/// and of the next one (steady state), and batch throughput at each of `threads` (default 1, 4 and all cores), as
/// one JSON line. In Full mode the judge model loads before the passes (`judge_first_call_s`: the
/// load and one batch), and each throughput run uses its own redactor whose judge runs on that many threads. On
/// Linux the line ends with the peak resident memory.
pub(crate) fn bench(
    paths: &[PathBuf],
    cold: bool,
    b: &RedactorBuilder,
    threads: Option<&[usize]>,
) -> Result<(), String> {
    let texts = corpus::load_texts(paths)?;
    if texts.is_empty() {
        return Err("the benchmark corpus is empty".into());
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let r = b.clone().try_build().map_err(|e| e.to_string())?;
    let t0 = std::time::Instant::now();
    let _ = r.analyze("warm up: DNI 12345678Z");
    let first = t0.elapsed().as_secs_f64();
    let t1 = std::time::Instant::now();
    if !cold {
        r.warm_up();
    }
    let warm = t1.elapsed().as_secs_f64();
    let mut out = serde_json::json!({"engine": "rust", "mode": r.mode().as_str(), "texts": refs.len(), "cold": cold,
        "first_call_s": first, "warm_up_s": warm});
    if r.mode().judges() {
        let t2 = std::time::Instant::now();
        r.analyze(JUDGE_WARM_TEXT).map_err(|e| e.to_string())?;
        out["judge_first_call_s"] = serde_json::json!(t2.elapsed().as_secs_f64());
    }
    // the first pass also compiles what the warm-up texts did not reach (lazy patterns)
    let first_pass = pass_latencies(&r, &refs);
    let steady = pass_latencies(&r, &refs);
    out.as_object_mut().expect("a JSON object").extend(latency_summary(&first_pass, "first_pass_"));
    out.as_object_mut().expect("a JSON object").extend(latency_summary(&steady, ""));
    drop(r);
    let ncpu = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let counts = threads.map_or_else(|| vec![1, 4, ncpu], <[usize]>::to_vec);
    let mut thr = serde_json::Map::new();
    for n in counts {
        thr.insert(format!("threads_{n}"), throughput(b, &refs, n)?);
    }
    out["batch"] = serde_json::Value::Object(thr);
    out["cores"] = serde_json::json!(ncpu);
    if let Some(mb) = peak_rss_mb() {
        out["peak_rss_mb"] = serde_json::json!(mb);
    }
    println!("{out}");
    Ok(())
}

/// A synthetic text with judge candidates, to load the model before the timed passes.
const JUDGE_WARM_TEXT: &str = "ref 9876543 and code XK5512903 at 27 Whitmore Road";

/// Seconds and texts per second of `analyze_batch` on a pool of `n` threads, with a judge on `n` threads (loaded
/// and run once untimed).
fn throughput(b: &RedactorBuilder, refs: &[&str], n: usize) -> Result<serde_json::Value, String> {
    let r = b.clone().judge_threads(n).try_build().map_err(|e| e.to_string())?;
    r.analyze(JUDGE_WARM_TEXT).map_err(|e| e.to_string())?;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(n).build().map_err(|e| e.to_string())?;
    let a = std::time::Instant::now();
    let res = pool.install(|| r.analyze_batch(refs));
    let dt = a.elapsed().as_secs_f64();
    assert_eq!(res.len(), refs.len());
    Ok(serde_json::json!({"seconds": dt, "texts_per_s": refs.len() as f64 / dt}))
}

/// The peak resident memory of this process in MiB (`VmHWM`), on Linux.
fn peak_rss_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: f64 =
        status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb / 1024.0)
}

/// One single-thread pass over the first `n` texts (for profilers and `OPENANONYMIZER_RX_STATS=1`).
pub(crate) fn profile(r: &Redactor, paths: &[PathBuf], n: usize) -> Result<(), String> {
    let texts = corpus::load(paths)?;
    let tw = std::time::Instant::now();
    r.warm_up();
    eprintln!("warm-up (compile all patterns) {:.2}s", tw.elapsed().as_secs_f64());
    let t0 = std::time::Instant::now();
    let mut k = 0;
    for (_, _, t) in texts.iter().take(n) {
        k += matches(r, t);
    }
    eprintln!("{} texts single-thread {:.3}s ({k} matches)", n.min(texts.len()), t0.elapsed().as_secs_f64());
    openanonymizer_core::matching::stats::dump();
    Ok(())
}

/// Steady-state driver for profilers and `/usr/bin/time -l`: warm up, one untimed pass (lazy patterns), then
/// `passes` timed passes over the corpus on `threads` threads (one persistent pool). The untimed pass runs on the
/// same pool as the timed ones, so every worker's per-thread regex caches are warm before timing starts. `loop 0 T`
/// measures the start-up cost alone, so `(loop N T) - (loop 0 T)` is the steady-state cost of N passes.
pub(crate) fn steady(r: &Redactor, paths: &[PathBuf], passes: usize, threads: usize) -> Result<(), String> {
    let texts = corpus::load_texts(paths)?;
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    r.warm_up();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads.max(1)).build().map_err(|e| e.to_string())?;
    if threads <= 1 {
        for t in &refs {
            let _ = r.analyze(t);
        }
    } else {
        let _ = pool.install(|| r.analyze_batch(&refs));
    }
    let t0 = std::time::Instant::now();
    let mut k = 0usize;
    for _ in 0..passes {
        if threads <= 1 {
            for t in &refs {
                k += matches(r, t);
            }
        } else {
            k += pool.install(|| r.analyze_batch(&refs)).iter().flatten().map(|a| a.matches.len()).sum::<usize>();
        }
    }
    let dt = t0.elapsed().as_secs_f64();
    let tps = (passes * refs.len()) as f64 / dt;
    eprintln!("{passes} passes x {} texts on {threads} threads: {dt:.3}s, {tps:.0} texts/s ({k} matches)", refs.len());
    Ok(())
}

/// Per-stage cost over a corpus (after warm-up and one untimed pass) from `Redactor::analyze_with_stats`, the regex
/// compile time per family, and the overhead of collecting: passes run off, on, on, off, so drift in machine load
/// affects both sides alike.
pub(crate) fn stats(r: &Redactor, paths: &[PathBuf]) -> Result<(), String> {
    use openanonymizer_core::observe::{self, Stats};
    let texts = corpus::load_texts(paths)?;
    if texts.is_empty() {
        return Err("the corpus is empty".into());
    }
    r.warm_up();
    for t in &texts {
        let _ = r.analyze(t);
    }
    let pass_off = || {
        let t0 = std::time::Instant::now();
        for t in &texts {
            let _ = r.analyze(t);
        }
        t0.elapsed().as_secs_f64()
    };
    // collecting only: the stats are kept in a pre-allocated vector and merged after the clock stops
    let mut agg = Stats::default();
    let mut kept: Vec<Stats> = Vec::with_capacity(texts.len());
    let mut pass_on = |keep: bool| {
        let t0 = std::time::Instant::now();
        for t in &texts {
            if let (Ok((_, st)), true) = (r.analyze_with_stats(t), keep) {
                kept.push(st);
            }
        }
        t0.elapsed().as_secs_f64()
    };
    let off = pass_off();
    let on = pass_on(true) + pass_on(false);
    let off = off + pass_off();
    for st in &kept {
        agg.merge(st);
    }
    let n = texts.len() as f64;
    println!("texts {}  stats on {on:.3}s  off {off:.3}s  (on/off {:.3})", texts.len(), on / off);
    println!("{:<14} {:>10} {:>8} {:>7}", "stage", "us/text", "calls", "share");
    let mut v: Vec<_> = agg.stages.iter().collect();
    v.sort_by_key(|(_, s)| std::cmp::Reverse(s.ns));
    for (k, s) in v {
        let share = 100.0 * s.ns as f64 / agg.total_ns.max(1) as f64;
        println!("{k:<14} {:>10.2} {:>8} {share:>6.1}%", s.ns as f64 / 1e3 / n, s.calls);
    }
    println!("total          {:>10.2}", agg.total_ns as f64 / 1e3 / n);
    let json = |e: serde_json::Result<String>| e.map_err(|e| e.to_string());
    println!("counts: {}", json(serde_json::to_string(&agg.counts))?);
    println!("matches: {}", json(serde_json::to_string(&agg.matches))?);
    println!("compile: {}", json(serde_json::to_string(&observe::compile_stats()))?);
    Ok(())
}

/// Allocation calls and bytes per text in the steady state (after warm-up and one untimed pass), as one JSON line.
#[cfg(feature = "count-alloc")]
pub(crate) fn allocs(r: &Redactor, paths: &[PathBuf]) -> Result<(), String> {
    use crate::count_alloc::{BYTES, CALLS};
    use std::sync::atomic::Ordering::Relaxed;
    let texts = corpus::load_texts(paths)?;
    if texts.is_empty() {
        return Err("the corpus is empty".into());
    }
    r.warm_up();
    for t in &texts {
        let _ = r.analyze(t);
    }
    let (c0, b0) = (CALLS.load(Relaxed), BYTES.load(Relaxed));
    let mut per: Vec<u64> = Vec::with_capacity(texts.len());
    for t in &texts {
        let a = CALLS.load(Relaxed);
        let _ = r.analyze(t);
        per.push(CALLS.load(Relaxed) - a);
    }
    let (c1, b1) = (CALLS.load(Relaxed), BYTES.load(Relaxed));
    per.sort_unstable();
    let q = |p: f64| quantile(&per, p);
    let n = texts.len() as f64;
    let out = serde_json::json!({"texts": texts.len(), "allocs_per_text": (c1 - c0) as f64 / n,
        "bytes_per_text": (b1 - b0) as f64 / n, "p50": q(0.5), "p95": q(0.95), "p99": q(0.99)});
    println!("{out}");
    Ok(())
}
