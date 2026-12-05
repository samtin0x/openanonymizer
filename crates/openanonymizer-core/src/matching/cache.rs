//! Compiled regexes and their search state.
//!
//! A rule's regex is searched in two ways: anchored at a given start (match, full match, the scanned rules, the
//! cue dispatch and the lookaround checks) and unanchored (search). Each way has its own engine, built when it is
//! first needed:
//!
//! - [`Forward`] answers anchored searches. A lazy DFA finds the match end, then the bounded backtracker (or, for a
//!   span too long for it, the PikeVM) finds the groups on just that span. It needs only the forward NFA.
//! - [`Meta`], regex-automata's meta engine, answers unanchored searches. It also builds a reverse NFA (to find
//!   where a match starts), literal prefilters and the engines that use them.
//!
//! Most rules are only ever searched one way, so most never build the meta engine. Its reverse NFA is the largest
//! part of a big Unicode word list, and its per-thread state (a lazy DFA cache per direction, a PikeVM cache whose
//! slot table grows with the NFA times the capture slots) is most of what a thread holds.
//!
//! regex-automata keeps a regex's scratch space in an internal pool: the first thread that uses it owns a fast
//! slot, and every other thread goes through a mutex-guarded stack. With hundreds of shared patterns and rayon
//! workers, that is a lock round trip per search on every worker but one, and every capture search also allocated
//! a fresh `Captures`. So each engine keeps its scratch space itself ([`Scratch`]): per thread for a small engine,
//! in a pool of its own for a large one.

use super::scratch::Scratch;
use regex_automata::nfa::thompson::{self, backtrack, pikevm};
use regex_automata::util::captures::Captures;
use regex_automata::util::syntax;
use regex_automata::{hybrid, meta, Input, Match};
use std::sync::OnceLock;

/// The size limit of a compiled NFA.
const NFA_SIZE_LIMIT: usize = 256 << 20;
/// The lazy DFA cache of one regex, per thread and direction.
const CACHE_CAPACITY: usize = 8 << 20;
/// The backtracker's visited set per thread, in bytes: at least this, and enough for spans of
/// [`BACKTRACK_SPAN`] bytes on large NFAs.
const VISITED_CAPACITY: usize = 256 << 10;
/// The span, in bytes, that the backtracker handles on any NFA; longer spans of large NFAs go to the PikeVM.
const BACKTRACK_SPAN: usize = 64;

/// The meta engine for unanchored searches, with the configuration every rule uses.
pub(crate) fn build_meta(pat: &str) -> Result<meta::Regex, String> {
    meta::Regex::builder()
        .configure(
            meta::Config::new().nfa_size_limit(Some(NFA_SIZE_LIMIT)).hybrid_cache_capacity(CACHE_CAPACITY).dfa(false),
        )
        .syntax(syntax::Config::new().utf8(true).unicode(true))
        .build(pat)
        .map_err(|e| format!("{e}"))
}

/// A regex whose engines are built on first use: [`Forward`] for anchored searches, [`Meta`] for unanchored ones.
pub(crate) struct Regex {
    pattern: String,
    /// The compile family its builds are timed under.
    family: &'static str,
    forward: OnceLock<Result<Forward, String>>,
    meta: OnceLock<Result<Meta, String>>,
}

impl Regex {
    /// A regex for `pattern`; nothing is compiled yet.
    pub(crate) fn new(pattern: String, family: &'static str) -> Regex {
        Regex { pattern, family, forward: OnceLock::new(), meta: OnceLock::new() }
    }

    fn try_forward(&self) -> Result<&Forward, &str> {
        let built =
            self.forward.get_or_init(|| crate::observe::timed_compile(self.family, || Forward::new(&self.pattern)));
        built.as_ref().map_err(String::as_str)
    }

    fn try_meta(&self) -> Result<&Meta, &str> {
        let built = self
            .meta
            .get_or_init(|| crate::observe::timed_compile(self.family, || build_meta(&self.pattern).map(Meta::new)));
        built.as_ref().map_err(String::as_str)
    }

    /// Whether the engine of a search anchored (or not) builds. Rule patterns are checked by [`Regex::validate`];
    /// a prefilter that does not build is skipped instead.
    pub(crate) fn builds(&self, anchored: bool) -> bool {
        if anchored {
            self.try_forward().is_ok()
        } else {
            self.try_meta().is_ok()
        }
    }

    /// Build the engine of anchored searches now (otherwise on first use); a failure is reported on that use.
    pub(crate) fn prepare_anchored(&self) {
        let _ = self.try_forward();
    }

    /// Build both engines now, or report why one does not build.
    pub(crate) fn validate(&self) -> Result<(), String> {
        self.try_forward().map_err(str::to_owned)?;
        self.try_meta().map_err(str::to_owned)?;
        Ok(())
    }

    fn forward(&self) -> &Forward {
        self.try_forward().unwrap_or_else(|e| panic!("pattern {:?}: {e}", self.pattern))
    }

    fn meta(&self) -> &Meta {
        self.try_meta().unwrap_or_else(|e| panic!("pattern {:?}: {e}", self.pattern))
    }

    /// The leftmost-first match in `input`.
    ///
    /// # Panics
    ///
    /// If the engine of this kind of search does not build ([`Regex::validate`] reports it).
    #[inline]
    pub(crate) fn find(&self, input: &Input<'_>) -> Option<Match> {
        if input.get_anchored().is_anchored() {
            self.forward().find(input)
        } else {
            self.meta().find(input)
        }
    }

    /// The groups of the leftmost-first match in `input`; `f` reads them.
    ///
    /// # Panics
    ///
    /// As [`Regex::find`].
    #[inline]
    pub(crate) fn captures<R>(&self, input: &Input<'_>, f: impl FnOnce(&Captures) -> R) -> R {
        if input.get_anchored().is_anchored() {
            self.forward().captures(input, f)
        } else {
            self.meta().captures(input, f)
        }
    }
}

struct Slot {
    cache: meta::Cache,
    caps: Option<Captures>,
}

/// A meta regex with its scratch state.
pub(crate) struct Meta {
    re: meta::Regex,
    scratch: Scratch<Slot>,
}

impl Meta {
    fn new(re: meta::Regex) -> Meta {
        let scratch = Scratch::for_engine(re.memory_usage());
        Meta { re, scratch }
    }

    #[inline]
    fn with<R>(&self, f: impl FnOnce(&meta::Regex, &mut Slot) -> R) -> R {
        self.scratch.with(|| Slot { cache: self.re.create_cache(), caps: None }, |slot| f(&self.re, slot))
    }

    /// `meta::Regex::search` on this thread's cache.
    #[inline]
    fn find(&self, input: &Input<'_>) -> Option<Match> {
        self.with(|re, s| re.search_with(&mut s.cache, input))
    }

    /// `meta::Regex::search_captures` on this thread's cache and capture slots; `f` reads the result.
    #[inline]
    fn captures<R>(&self, input: &Input<'_>, f: impl FnOnce(&Captures) -> R) -> R {
        self.with(|re, s| {
            let caps = s.caps.get_or_insert_with(|| re.create_captures());
            re.search_captures_with(&mut s.cache, input, caps);
            f(caps)
        })
    }
}

/// The forward-only engines of anchored searches: the lazy DFA finds the match end, the bounded backtracker (or,
/// for a span too long for it, the PikeVM) the groups on just that span.
///
/// The backtracker and PikeVM caches of a search state are only created when they first run: the PikeVM's slot
/// table grows with the NFA times its capture slots, which for the word lists runs to tens of megabytes, and most
/// rules never need it.
pub(crate) struct Forward {
    dfa: hybrid::dfa::DFA,
    bt: backtrack::BoundedBacktracker,
    vm: pikevm::PikeVM,
    scratch: Scratch<ForwardSlot>,
}

struct ForwardSlot {
    dfa: hybrid::dfa::Cache,
    bt: Option<backtrack::Cache>,
    vm: Option<pikevm::Cache>,
    caps: Option<Captures>,
}

impl Forward {
    fn new(pat: &str) -> Result<Forward, String> {
        let err = |e: &dyn std::fmt::Display| format!("{e}");
        let nfa = thompson::Compiler::new()
            .syntax(syntax::Config::new().utf8(true).unicode(true))
            .configure(thompson::Config::new().nfa_size_limit(Some(NFA_SIZE_LIMIT)))
            .build(pat)
            .map_err(|e| err(&e))?;
        let dfa = hybrid::dfa::Builder::new()
            .configure(
                hybrid::dfa::Config::new()
                    // a Unicode word boundary makes the DFA quit on a non-ASCII byte: the backtracker or the
                    // PikeVM takes over
                    .unicode_word_boundary(true)
                    .cache_capacity(CACHE_CAPACITY)
                    .skip_cache_capacity_check(true),
            )
            .build_from_nfa(nfa.clone())
            .map_err(|e| err(&e))?;
        let visited = VISITED_CAPACITY.max(nfa.states().len() * (BACKTRACK_SPAN + 1) / 8);
        let bt = backtrack::Builder::new()
            .configure(backtrack::Config::new().visited_capacity(visited))
            .build_from_nfa(nfa.clone())
            .map_err(|e| err(&e))?;
        let scratch = Scratch::for_engine(nfa.memory_usage());
        let vm = pikevm::Builder::new().build_from_nfa(nfa).map_err(|e| err(&e))?;
        Ok(Forward { dfa, bt, vm, scratch })
    }

    #[inline]
    fn with<R>(&self, f: impl FnOnce(&Forward, &mut ForwardSlot) -> R) -> R {
        let create = || ForwardSlot { dfa: self.dfa.create_cache(), bt: None, vm: None, caps: None };
        self.scratch.with(create, |slot| f(self, slot))
    }

    /// The match at the (anchored) start of `input`.
    #[inline]
    fn find(&self, input: &Input<'_>) -> Option<Match> {
        self.with(|re, s| match re.dfa.try_search_fwd(&mut s.dfa, input) {
            Ok(m) => m.map(|hm| Match::new(hm.pattern(), input.start()..hm.offset())),
            // the lazy DFA quit on a Unicode word boundary: an NFA engine decides
            Err(_) => {
                re.search_slots(s, input);
                s.caps.as_ref().and_then(Captures::get_match)
            }
        })
    }

    /// The groups of the match at the (anchored) start of `input`; `f` reads them.
    #[inline]
    fn captures<R>(&self, input: &Input<'_>, f: impl FnOnce(&Captures) -> R) -> R {
        self.with(|re, s| {
            match re.dfa.try_search_fwd(&mut s.dfa, input) {
                Ok(None) => s.caps.get_or_insert_with(|| re.vm.create_captures()).set_pattern(None),
                // the groups of the match that ends there: the same match, found on just its span
                Ok(Some(hm)) => re.search_slots(s, &input.clone().span(input.start()..hm.offset())),
                Err(_) => re.search_slots(s, input),
            }
            f(s.caps.as_ref().expect("the capture slots are set by the search"))
        })
    }

    /// An NFA engine's captures of the match at the start of `input`, into the slot's captures: the backtracker
    /// when the span fits its visited set, else the PikeVM.
    fn search_slots(&self, s: &mut ForwardSlot, input: &Input<'_>) {
        let caps = s.caps.get_or_insert_with(|| self.vm.create_captures());
        if input.get_span().len() <= self.bt.max_haystack_len() {
            let bt = s.bt.get_or_insert_with(|| self.bt.create_cache());
            if self.bt.try_search(bt, input, caps).is_ok() {
                return;
            }
        }
        self.vm.search(s.vm.get_or_insert_with(|| self.vm.create_cache()), input, caps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex_automata::Anchored;

    /// The groups as offsets, for comparing two engines.
    fn spans(caps: &Captures) -> Vec<Option<(usize, usize)>> {
        (0..caps.group_len()).map(|i| caps.get_group(i).map(|s| (s.start, s.end))).collect()
    }

    /// At every start of every text, the anchored match and groups of the forward engine are the meta engine's.
    fn agrees_with_meta(pattern: &str, texts: &[&str]) {
        let re = Regex::new(pattern.to_owned(), "test");
        let meta = build_meta(pattern).expect("a valid test pattern");
        let mut want = meta.create_captures();
        for t in texts {
            for s in t.char_indices().map(|(i, _)| i).chain(std::iter::once(t.len())) {
                let input = Input::new(*t).span(s..t.len()).anchored(Anchored::Yes);
                meta.search_captures(&input, &mut want);
                assert_eq!(re.find(&input), want.get_match(), "{pattern:?} on {t:?} at {s}");
                assert_eq!(re.captures(&input, spans), spans(&want), "{pattern:?} on {t:?} at {s}");
            }
        }
    }

    #[test]
    fn anchored_searches_agree_with_the_meta_engine() {
        let texts = ["ab abc abcd", "a-12 bb-3", "", "x"];
        agrees_with_meta(r"(a|ab)(c|bcd)?", &texts);
        agrees_with_meta(r"(?P<word>[a-z]+)(?:-(?P<num>\d+))?\b", &texts);
        // a group that ends at the match end, checked against the text after it
        agrees_with_meta(r"(?P<x>[a-z]+)(?:\s|$)", &texts);
    }

    #[test]
    fn a_unicode_word_boundary_on_non_ascii_text_falls_back_to_the_nfa_engines() {
        agrees_with_meta(r"\b(?P<w>\w+)\b", &["été déjà vu", "naïve x", "日本 語"]);
    }

    #[test]
    fn a_long_match_of_a_large_nfa_is_captured_by_the_pikevm() {
        // over 64 bytes on an NFA of tens of thousands of states: too long for the backtracker's visited set
        let long = "é".repeat(150);
        agrees_with_meta(r"(?P<run>[\p{L}\p{N}_]{0,200})(?P<end>\.?)", &[&long, &format!("{long}.")]);
    }
}
