//! Where a regex engine keeps its mutable search state (lazy DFA caches, backtracker and PikeVM caches, capture
//! slots): one per thread for small engines, a pool shared by every thread for large ones.
//!
//! Most of a cache's size is proportional to its NFA: a lazy DFA cache starts with sparse sets of every NFA state,
//! and the PikeVM's slot table is the NFA times its capture slots. For the large word lists that is megabytes per
//! cache, so one per thread per regex makes memory grow with the number of threads. A shared pool holds only as
//! many caches as threads search that regex at the same moment, at the price of a lock round trip per search; small
//! engines, which are most of the searches, keep the lock-free per-thread slot.
//!
//! A per-thread slot lives in the engine (`ThreadLocal`), so it is freed with it. `ThreadLocal` recycles the ids of
//! exited threads, so a new thread adopts the warm caches of one that exited (thread-per-request callers, rebuilt
//! rayon pools) instead of rebuilding them.

use std::cell::Cell;
use std::sync::{Mutex, PoisonError};
use thread_local::ThreadLocal;

/// The heap size of an engine (its compiled automata) from which its search state is pooled instead of kept per
/// thread.
pub(super) const SHARED_FROM_BYTES: usize = 256 << 10;

thread_local! {
    /// Set while this thread only warms engines up: it keeps none of the search states it creates.
    static TRANSIENT: Cell<bool> = const { Cell::new(false) };
}

/// Puts back the previous mode of the thread, also when the warm-up panics.
#[cfg(feature = "parallel")]
struct TransientGuard(bool);

#[cfg(feature = "parallel")]
impl Drop for TransientGuard {
    fn drop(&mut self) {
        let _ = TRANSIENT.try_with(|t| t.set(self.0));
    }
}

/// Run `f` without keeping, for this thread, the search states it creates: for compiling engines on helper threads
/// that will not search afterwards. A large engine's pool keeps one of them.
#[cfg(feature = "parallel")]
pub(crate) fn transient<R>(f: impl FnOnce() -> R) -> R {
    let _guard = TransientGuard(TRANSIENT.with(|t| t.replace(true)));
    f()
}

fn is_transient() -> bool {
    TRANSIENT.with(Cell::get)
}

/// The search state of one engine.
#[allow(clippy::large_enum_variant, reason = "the per-thread slots are read on every search: kept inline, not boxed")]
pub(super) enum Scratch<T: Send> {
    /// One per thread that has searched.
    PerThread(ThreadLocal<Cell<Option<Box<T>>>>),
    /// As many as threads have searched at the same moment.
    Shared(Mutex<Vec<Box<T>>>),
}

impl<T: Send> Scratch<T> {
    /// The scratch space of an engine whose compiled automata take `heap_bytes`.
    pub(super) fn for_engine(heap_bytes: usize) -> Scratch<T> {
        if heap_bytes >= SHARED_FROM_BYTES {
            Scratch::Shared(Mutex::new(Vec::new()))
        } else {
            Scratch::PerThread(ThreadLocal::new())
        }
    }

    /// Run `f` on a state of its own: taken out for the duration of the call, created by `create` when none is
    /// free (a nested search of the same engine on the same thread gets a temporary one).
    #[inline]
    pub(super) fn with<R>(&self, create: impl FnOnce() -> T, f: impl FnOnce(&mut T) -> R) -> R {
        match self {
            Scratch::PerThread(slots) => {
                let cell = slots.get_or_default();
                let (mut state, keep) = match cell.take() {
                    Some(state) => (state, true),
                    None => (Box::new(create()), !is_transient()),
                };
                let r = f(&mut state);
                if keep {
                    cell.set(Some(state));
                }
                r
            }
            Scratch::Shared(pool) => {
                // the lock is never held while searching: a panic in `f` cannot poison it with a half-done update
                let taken = pool.lock().unwrap_or_else(PoisonError::into_inner).pop();
                let mut state = taken.unwrap_or_else(|| Box::new(create()));
                let r = f(&mut state);
                let mut pool = pool.lock().unwrap_or_else(PoisonError::into_inner);
                if pool.is_empty() || !is_transient() {
                    pool.push(state);
                }
                r
            }
        }
    }
}

impl<T: Send> std::fmt::Debug for Scratch<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Scratch::PerThread(_) => "Scratch::PerThread",
            Scratch::Shared(_) => "Scratch::Shared",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_pool_holds_as_many_states_as_concurrent_searches() {
        let scratch: Scratch<u32> = Scratch::for_engine(SHARED_FROM_BYTES);
        let created = std::sync::atomic::AtomicUsize::new(0);
        let create = || {
            created.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            0
        };
        for _ in 0..10 {
            scratch.with(create, |n| *n += 1);
        }
        // nested: the outer search holds one state, so the inner one needs a second
        scratch.with(create, |_| scratch.with(create, |_| ()));
        assert_eq!(created.load(std::sync::atomic::Ordering::Relaxed), 2);
        let Scratch::Shared(pool) = &scratch else { panic!("a large engine pools its state") };
        assert_eq!(pool.lock().map_or(0, |p| p.len()), 2);
    }

    #[cfg(feature = "parallel")]
    #[test]
    fn a_warming_thread_keeps_no_state_of_its_own() {
        let small: Scratch<u32> = Scratch::for_engine(0);
        let large: Scratch<u32> = Scratch::for_engine(SHARED_FROM_BYTES);
        transient(|| {
            small.with(|| 7, |n| *n += 1);
            large.with(|| 7, |_| large.with(|| 7, |n| *n += 1));
        });
        assert_eq!(small.with(|| 0, |n| *n), 0, "the state created while warming was not kept");
        let Scratch::Shared(pool) = &large else { panic!("a large engine pools its state") };
        assert_eq!(pool.lock().map_or(0, |p| p.len()), 1, "the pool keeps one state of the two");
    }

    #[test]
    fn a_small_engine_keeps_one_state_per_thread() {
        let scratch: Scratch<u32> = Scratch::for_engine(0);
        for _ in 0..3 {
            scratch.with(|| 0, |n| *n += 1);
        }
        assert_eq!(scratch.with(|| 0, |n| *n), 3);
        std::thread::scope(|s| {
            s.spawn(|| assert_eq!(scratch.with(|| 0, |n| *n), 0, "a new thread starts with its own state"));
        });
    }
}
