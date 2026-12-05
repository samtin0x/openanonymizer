//! Optional per-pattern timing: with the `rx-stats` feature, set `OPENANONYMIZER_RX_STATS=1`; printed by
//! [`dump`]. Without the feature the guard is a zero-sized no-op.

#[cfg(not(feature = "rx-stats"))]
pub use off::{dump, Guard};
#[cfg(feature = "rx-stats")]
pub use timed::{dump, Guard};

#[cfg(feature = "rx-stats")]
mod timed {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var("OPENANONYMIZER_RX_STATS").is_ok());
    /// (pattern prefix, operation) -> (calls, nanoseconds)
    type Timings = HashMap<(String, &'static str), (u64, u128)>;
    static T: LazyLock<Mutex<Timings>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    #[derive(Debug)]
    pub struct Guard<'a> {
        p: &'a str,
        k: &'static str,
        t: Option<std::time::Instant>,
    }
    impl<'a> Guard<'a> {
        #[inline]
        #[must_use]
        pub fn new(p: &'a str, k: &'static str) -> Guard<'a> {
            Guard { p, k, t: if *ON { Some(std::time::Instant::now()) } else { None } }
        }
    }
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            if let Some(t) = self.t {
                // a poisoned lock only means another thread panicked mid-update: the timings are still usable
                let mut m = T.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let e = m.entry((self.p.chars().take(70).collect(), self.k)).or_insert((0, 0));
                e.0 += 1;
                e.1 += t.elapsed().as_nanos();
            }
        }
    }
    pub fn dump() {
        let m = T.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut v: Vec<_> = m.iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.1 .1));
        for ((p, k), (n, ns)) in v.iter().take(40) {
            #[allow(clippy::cast_precision_loss, reason = "milliseconds for a report, rounded to one decimal")]
            let ms = *ns as f64 / 1e6;
            eprintln!("{ms:>9.1}ms {n:>8} {k:12} {p:?}");
        }
    }
}

#[cfg(not(feature = "rx-stats"))]
mod off {
    /// No-op timing guard (build with the `rx-stats` feature for timings).
    #[derive(Debug)]
    pub struct Guard;
    impl Guard {
        #[inline]
        #[must_use]
        pub fn new(_p: &str, _k: &'static str) -> Guard {
            Guard
        }
    }
    pub fn dump() {
        eprintln!("regex timings: build with `--features rx-stats` and set OPENANONYMIZER_RX_STATS=1");
    }
}
