//! The bound on the backtracking engine's work in one call, and the record of a call it cut short.
//!
//! Most rules run on finite automata, in time linear in the text. The few that need lookarounds or backreferences
//! the automata cannot express run on a backtracking engine, which stops a run after [`BACKTRACK_LIMIT`] steps. A
//! run stopped there has no answer: the text may hold a match it did not reach. Every analysis therefore runs as a
//! [`scan`]: a stopped run marks the scan incomplete, and from then on the scan skips every other backtracking run,
//! since no answer can make it complete again. One call so spends at most one run's step limit on a pathological
//! pattern, and the caller learns that the result is incomplete instead of getting a silent miss.
//!
//! Outside a scan (the module-level tools that call a rule directly) runs are never skipped and a stopped run is a
//! plain "no match".
use std::cell::Cell;

/// The step limit of one backtracking run (fancy-regex's backtrack limit). No run on the golden corpus reaches it
/// (34,228 texts, about four backtracking runs per text).
pub(crate) const BACKTRACK_LIMIT: usize = 10_000_000;

#[derive(Clone, Copy, Debug, Default)]
struct State {
    active: bool,
    incomplete: bool,
    runs: usize,
}

thread_local! {
    static STATE: Cell<State> = const { Cell::new(State { active: false, incomplete: false, runs: 0 }) };
}

#[cfg(test)]
thread_local! {
    /// Tests only: the run of every scan on this thread that stops as if it had reached its step limit.
    static STOP_AT: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Tests only: make run `n` (1-based) of every scan on this thread stop as if it had reached its step limit, so
/// the engine's handling of an incomplete scan can be tested on ordinary texts. None turns it off.
#[cfg(test)]
pub(crate) fn stop_run_in_tests(n: Option<usize>) {
    STOP_AT.with(|s| s.set(n));
}

/// What a scan found out about its own coverage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// Every backtracking run of the scan finished (none stopped at its limit or was skipped).
    pub complete: bool,
    /// The backtracking runs the scan started.
    pub runs: usize,
}

/// Restores the enclosing scan's state when a scan ends, also on a panic.
struct Restore(State);

impl Drop for Restore {
    fn drop(&mut self) {
        STATE.with(|s| s.set(self.0));
    }
}

/// Run `f` as one scan on this thread. A scan inside another one is independent of it, and the outer one goes on
/// where it was when the inner one ends.
pub(crate) fn scan<R>(f: impl FnOnce() -> R) -> (R, Outcome) {
    let outer = STATE.with(|s| s.replace(State { active: true, incomplete: false, runs: 0 }));
    let restore = Restore(outer);
    let r = f();
    let inner = STATE.with(Cell::get);
    drop(restore);
    (r, Outcome { complete: !inner.incomplete, runs: inner.runs })
}

/// Whether a backtracking run may start: false once the current scan is incomplete. Counts the run.
#[inline]
pub(crate) fn begin_run() -> bool {
    STATE.with(|s| {
        let mut st = s.get();
        if !st.active {
            return true;
        }
        if st.incomplete {
            return false;
        }
        st.runs += 1;
        #[cfg(test)]
        if STOP_AT.with(Cell::get) == Some(st.runs) {
            st.incomplete = true;
            s.set(st);
            return false;
        }
        s.set(st);
        true
    })
}

/// Record that a backtracking run stopped before it had an answer (at its step limit, or out of stack).
#[inline]
pub(crate) fn stopped() {
    STATE.with(|s| {
        let mut st = s.get();
        if st.active {
            st.incomplete = true;
            s.set(st);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_run_makes_the_scan_incomplete_and_skips_the_rest() {
        let ((), out) = scan(|| {
            assert!(begin_run());
            assert!(begin_run());
            stopped();
            assert!(!begin_run(), "an incomplete scan skips further runs");
        });
        assert_eq!(out, Outcome { complete: false, runs: 2 });
        let ((), clean) = scan(|| assert!(begin_run()));
        assert_eq!(clean, Outcome { complete: true, runs: 1 }, "a new scan starts complete");
    }

    #[test]
    fn outside_a_scan_nothing_is_recorded_or_skipped() {
        stopped();
        assert!(begin_run());
        let ((), out) = scan(|| ());
        assert_eq!(out, Outcome { complete: true, runs: 0 });
    }

    #[test]
    fn nested_scans_are_independent() {
        let ((), outer) = scan(|| {
            assert!(begin_run());
            let ((), inner) = scan(stopped);
            assert!(!inner.complete);
            assert!(begin_run(), "the inner scan's stop does not leak out");
        });
        assert_eq!(outer, Outcome { complete: true, runs: 2 });
    }

    #[test]
    fn a_rule_that_reaches_its_step_limit_stops_the_scan() {
        use crate::matching::{RuleSpec, Rx};
        use crate::text::Text;
        // exponential on a run of "a" without a "c"; the lookahead keeps it on the backtracking engine
        let rx = Rx::from_spec(&RuleSpec {
            backtrack: Some(r"(?=a)(?:a*)*c|a".into()),
            prefilter: Some(r"(?:a*)*c|a".into()),
            ..RuleSpec::default()
        });
        assert_eq!(rx.engine(), "backtrack");
        let t = Text::new(&format!("x{}", "a".repeat(22)));
        let (found, out) = scan(|| rx.find(&t, 0, t.len()).map(|m| (m.start, m.end)));
        assert!(!out.complete, "start 1 needs more than {BACKTRACK_LIMIT} steps");
        assert_eq!(found, None, "the later starts are skipped, not searched");
        assert_eq!(out.runs, 1);
        let short = Text::new(&format!("x{}", "a".repeat(12)));
        let (found, out) = scan(|| rx.find(&short, 0, short.len()).map(|m| (m.start, m.end)));
        assert_eq!((found, out.complete), (Some((1, 2)), true), "within the limit: the full answer");
    }

    #[test]
    fn the_test_hook_stops_the_chosen_run() {
        stop_run_in_tests(Some(2));
        let ((), out) = scan(|| {
            assert!(begin_run());
            assert!(!begin_run());
            assert!(!begin_run());
        });
        stop_run_in_tests(None);
        assert_eq!(out, Outcome { complete: false, runs: 2 });
    }

    #[test]
    fn a_panic_inside_a_scan_restores_the_state() {
        let caught = std::panic::catch_unwind(|| scan(|| -> () { panic!("inside a scan") }));
        assert!(caught.is_err());
        stopped();
        assert!(begin_run(), "no scan is left active on this thread");
    }
}
