//! Searching with a compiled rule: the fast paths, the regex engine with its checks in code, and the
//! backtracking fallback.

use super::super::charset::CharSet;
use super::super::stats;
use super::{Fast, Rx, RxMatch, Simple, Tail};
use crate::text::Text;
use regex_automata::util::captures::Captures;
use regex_automata::{Anchored, Input};

/// One run of the backtracking engine from byte `at` of `hay`. None when there is no match, and also when the
/// current scan already stopped early (the run is skipped) or this run stops at its step limit (the scan is then
/// marked incomplete): see [`crate::engine::limits`].
fn run_backtrack<'h>(re: &fancy_regex::Regex, hay: &'h str, at: usize) -> Option<fancy_regex::Captures<'h>> {
    if !crate::engine::limits::begin_run() {
        return None;
    }
    re.captures_from_pos(hay, at).unwrap_or_else(|_| {
        crate::engine::limits::stopped();
        None
    })
}

impl Rx {
    fn mk(&self, t: &Text, caps: &Captures, body_group: bool) -> RxMatch {
        let (s, mut e) = {
            let sp = caps.get_group(0).expect("a match has its overall span");
            (t.char_index(sp.start), t.char_index(sp.end))
        };
        let off = usize::from(body_group);
        if body_group {
            let sp = caps.get_group(1).expect("a rule that consumes a tail always captures its body");
            e = t.char_index(sp.end);
        }
        let mut groups = Vec::with_capacity(self.ngroups);
        for k in 1..=self.ngroups {
            groups.push(caps.get_group(k + off).map(|sp| (t.char_index(sp.start), t.char_index(sp.end))));
        }
        RxMatch { start: s, end: e, groups, group_names: self.group_names.clone() }
    }

    fn mk_fancy(&self, t: &Text, caps: &fancy_regex::Captures<'_>) -> RxMatch {
        let m0 = caps.get(0).expect("a match has its overall span");
        let mut groups = Vec::with_capacity(self.ngroups);
        for k in 1..=self.ngroups {
            groups.push(caps.get(k).map(|m| (t.char_index(m.start()), t.char_index(m.end()))));
        }
        RxMatch {
            start: t.char_index(m0.start()),
            end: t.char_index(m0.end()),
            groups,
            group_names: self.group_names.clone(),
        }
    }

    /// The reported end of a match from its overall end, without a capture search: a one-character tail
    /// consumed one character, unless it may also match the end of the text and the match ends there (then
    /// only the capture search can tell: None). None as well for a general tail.
    #[inline]
    fn body_end(f: &Fast, t: &Text, e_byte: usize, hay_len: usize) -> Option<usize> {
        match f.tail {
            Tail::None => Some(t.char_index(e_byte)),
            Tail::OneChar { or_end } if !(or_end && e_byte == hay_len) => Some(t.char_index(e_byte) - 1),
            _ => None,
        }
    }

    fn starts_ok(&self, t: &Text, s: usize, end: usize) -> bool {
        for lb in &self.starts.before {
            let p = s + lb.at;
            if p > end {
                return false; // the characters before p are past the end: no match starts at s
            }
            let ok = if p < lb.width {
                false
            } else if let (Some(tab), true) = (&lb.ascii, (t.ch(p - 1) as u32) < 128) {
                tab[t.ch(p - 1) as usize]
            } else {
                lb.rx.find_exact(t, p - lb.width, p).is_some()
            };
            if ok == lb.negate {
                return false;
            }
        }
        self.starts.ahead.iter().all(|la| la.rx.find_anchored(t, s + la.at, end).is_some() != la.negate)
    }

    fn after_ok(f: &Fast, t: &Text, e: usize, end: usize) -> bool {
        f.after.iter().all(|la| la.rx.find_anchored(t, e, end).is_some() != la.negate)
    }

    fn backtrack_at(&self, t: &Text, s: usize, end: usize, full: bool) -> Option<RxMatch> {
        let bt = self.backtrack.as_ref()?;
        let _g = stats::Guard::new(&self.pattern, "backtrack_at");
        let hay = &t.as_str()[..t.byte(end)];
        let re = if full { bt.full() } else { bt.anchored() };
        let caps = run_backtrack(re, hay, t.byte(s))?;
        Some(self.mk_fancy(t, &caps))
    }

    /// [`backtrack_at`](Rx::backtrack_at) for an anchored match or full match: the prefilter, a superset of the
    /// pattern, must first match at `s` (most anchored calls fail there, without the backtracking engine).
    fn gated_backtrack_at(&self, t: &Text, s: usize, end: usize, full: bool) -> Option<RxMatch> {
        let bt = self.backtrack.as_ref()?;
        if let Some(pre) = bt.gate_anchored.then(|| bt.pre(true)).flatten() {
            let hay = &t.as_str()[..t.byte(end)];
            pre.find(&Input::new(hay).span(t.byte(s)..hay.len()).anchored(Anchored::Yes))?;
        }
        self.backtrack_at(t, s, end, full)
    }

    /// Anchored matches and full matches of a backtracking rule skip the prefilter check, for a caller that only
    /// tries starts where it already knows a match can begin (the cue dispatch, behind its literal-prefix gate).
    #[must_use]
    pub fn without_anchored_prefilter(mut self) -> Rx {
        if let Some(bt) = &mut self.backtrack {
            bt.gate_anchored = false;
        }
        self
    }

    /// The leftmost match in `pos..end`.
    ///
    /// # Panics
    ///
    /// If a variant compiled on first use does not compile; [`Rx::validate`] reports that as an error up front.
    pub fn find(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let end = end.min(t.len());
        if pos > end {
            return None;
        }
        if self.min_digit_run >= 2 && t.digit_run() < self.min_digit_run {
            return None;
        }
        if let Some(Simple::Run { set, min }) = &self.simple {
            return self.run_search(set, *min, t, pos, end);
        }
        match &self.fast {
            // an ordered alternation has neither engine of its own
            None if !self.branches.is_empty() => {
                self.branches.iter().filter_map(|b| b.find(t, pos, end)).min_by_key(|m| m.start)
            }
            None => self.backtrack_search(t, pos, end),
            Some(f @ Fast { scan_first: Some(fs), .. }) => {
                let _g = stats::Guard::new(&self.pattern, "scan_search");
                let at = |s: usize| {
                    (fs.has(t.ch(s)) && self.starts_ok(t, s, end)).then(|| self.fast_match_at(f, t, s, end))?
                };
                match &f.scan_gate {
                    Some(g) => g.starts(t, pos, end).find_map(at),
                    None => (pos..end).find_map(at),
                }
            }
            Some(f) => self.fast_search(f, t, pos, end),
        }
    }

    fn run_search(&self, set: &CharSet, min: usize, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let _g = stats::Guard::new(&self.pattern, "simple_search");
        let ch = t.chars();
        let mut i = pos;
        while i < end {
            if !set.has(ch[i]) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < end && set.has(ch[j]) {
                j += 1;
            }
            if j - i >= min {
                return Some(RxMatch::plain(i, j));
            }
            i = j; // every start inside this run has a shorter run
        }
        None
    }

    fn backtrack_search(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let bt = self.backtrack.as_ref()?;
        let _g = stats::Guard::new(&self.pattern, "backtrack_search");
        let hay = &t.as_str()[..t.byte(end)];
        if let Some(pre) = bt.pre(false) {
            // run the backtracking engine only where the prefilter can start a match
            let mut p = pos;
            loop {
                let s = {
                    let m = pre.find(&Input::new(hay).span(t.byte(p)..hay.len()))?;
                    t.char_index(m.start())
                };
                if self.starts_ok(t, s, end) {
                    if let Some(m) = self.backtrack_at(t, s, end, false) {
                        return Some(m);
                    }
                }
                p = s + 1;
                if p > end {
                    return None;
                }
            }
        }
        let caps = run_backtrack(bt.search(), hay, t.byte(pos))?;
        Some(self.mk_fancy(t, &caps))
    }

    fn fast_search(&self, f: &Fast, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let _g = stats::Guard::new(&self.pattern, "fast_search");
        let hay = &t.as_str()[..t.byte(end)];
        let mut p = pos;
        loop {
            let input = Input::new(hay).span(t.byte(p)..hay.len());
            let m = if self.ngroups == 0 {
                // the start checks first: a start that fails them needs no capture search for the body end
                let hm = f.re.find(&input)?;
                let s = t.char_index(hm.start());
                if !self.starts_ok(t, s, end) {
                    p = s + 1;
                    if p > end {
                        return None;
                    }
                    continue;
                }
                self.ungrouped(f, t, hay, hm)?
            } else {
                let m = f.re.captures(&input, |caps| caps.is_match().then(|| self.mk(t, caps, f.body_group())))?;
                if !self.starts_ok(t, m.start, end) {
                    p = m.start + 1;
                    if p > end {
                        return None;
                    }
                    continue;
                }
                m
            };
            if Self::after_ok(f, t, m.end, end) {
                return Some(m);
            }
            if let Some(m2) = self.backtrack_at(t, m.start, end, false) {
                return Some(m2);
            }
            p = m.start + 1;
            if p > end {
                return None;
            }
        }
    }

    /// The match of a rule without groups from its overall match `hm` (which includes a consumed tail): the end
    /// comes from the tail's shape when it can, else from a capture search on just that span, anchored at its
    /// start (the same path as the unanchored search, which found it first).
    fn ungrouped(&self, f: &Fast, t: &Text, hay: &str, hm: regex_automata::Match) -> Option<RxMatch> {
        let s = t.char_index(hm.start());
        if let Some(e) = Self::body_end(f, t, hm.end(), hay.len()) {
            return Some(RxMatch::plain(s, e));
        }
        let narrow = Input::new(hay).span(hm.start()..hm.end()).anchored(Anchored::Yes);
        f.re.captures(&narrow, |caps| caps.is_match().then(|| self.mk(t, caps, true)))
    }

    /// The match anchored at `pos` (ending at most at `end`).
    ///
    /// # Panics
    ///
    /// If a variant compiled on first use does not compile; [`Rx::validate`] reports that as an error up front.
    pub fn find_anchored(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let end = end.min(t.len());
        if pos > end {
            return None;
        }
        if let Some(sp) = &self.simple {
            let _g = stats::Guard::new(&self.pattern, "simple_match");
            let ch = t.chars();
            return match sp {
                Simple::Run { set, min } => {
                    let mut j = pos;
                    while j < end && set.has(ch[j]) {
                        j += 1;
                    }
                    (j - pos >= *min).then(|| RxMatch::plain(pos, j))
                }
                Simple::Seq(v) => (pos + v.len() <= end && v.iter().enumerate().all(|(k, cs)| cs.has(ch[pos + k])))
                    .then(|| RxMatch::plain(pos, pos + v.len())),
            };
        }
        if !self.starts_ok(t, pos, end) {
            return None;
        }
        match &self.fast {
            None if !self.branches.is_empty() => self.branches.iter().find_map(|b| b.find_anchored(t, pos, end)),
            None => self.gated_backtrack_at(t, pos, end, false),
            Some(f) => {
                let _g = stats::Guard::new(&self.pattern, "fast_match");
                self.fast_match_at(f, t, pos, end)
            }
        }
    }

    /// `find_anchored` on the regex engine once the start checks hold at `pos` (`0 <= pos <= end <= len`).
    fn fast_match_at(&self, f: &Fast, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let hay = &t.as_str()[..t.byte(end)];
        let input = Input::new(hay).span(t.byte(pos)..hay.len()).anchored(Anchored::Yes);
        let m = if self.ngroups == 0 {
            self.ungrouped(f, t, hay, f.re.find(&input)?)?
        } else {
            f.re.captures(&input, |caps| caps.is_match().then(|| self.mk(t, caps, f.body_group())))?
        };
        if Self::after_ok(f, t, m.end, end) {
            return Some(m);
        }
        self.backtrack_at(t, pos, end, false)
    }

    /// The match that spans exactly `pos..end`.
    ///
    /// # Panics
    ///
    /// If a variant compiled on first use does not compile; [`Rx::validate`] reports that as an error up front.
    pub fn find_exact(&self, t: &Text, pos: usize, end: usize) -> Option<RxMatch> {
        let end = end.min(t.len());
        if pos > end {
            return None;
        }
        if let Some(sp) = &self.simple {
            let _g = stats::Guard::new(&self.pattern, "simple_full");
            let ch = t.chars();
            let ok = match sp {
                Simple::Run { set, min } => end - pos >= *min && ch[pos..end].iter().all(|&c| set.has(c)),
                Simple::Seq(v) => end - pos == v.len() && v.iter().enumerate().all(|(k, cs)| cs.has(ch[pos + k])),
            };
            return ok.then(|| RxMatch::plain(pos, end));
        }
        if !self.starts_ok(t, pos, end) {
            return None;
        }
        match &self.fast {
            None if !self.branches.is_empty() => self.branches.iter().find_map(|b| b.find_exact(t, pos, end)),
            None => self.gated_backtrack_at(t, pos, end, true),
            Some(f) => {
                let _g = stats::Guard::new(&self.pattern, "fast_full");
                // a tail that needs a character never holds at the end of the (end-truncated) text
                let full = f.full.as_ref()?;
                let hay = &t.as_str()[..t.byte(end)];
                if let Tail::General { check } = &f.tail {
                    let at_end = Input::new(hay).span(hay.len()..hay.len()).anchored(Anchored::Yes);
                    check.find(&at_end)?;
                }
                let input = Input::new(hay).span(t.byte(pos)..hay.len()).anchored(Anchored::Yes);
                let m = full.captures(&input, |caps| caps.is_match().then(|| self.mk(t, caps, false)))?;
                if Self::after_ok(f, t, m.end, end) {
                    return Some(m);
                }
                self.backtrack_at(t, pos, end, true)
            }
        }
    }

    /// Every non-overlapping match in `pos..end`, left to right.
    pub fn find_all(&self, t: &Text, pos: usize, end: usize) -> Vec<RxMatch> {
        let end = end.min(t.len());
        if self.fast.is_none() && !self.branches.is_empty() {
            return self.branch_find_all(t, pos, end);
        }
        let mut out = vec![];
        let mut p = pos;
        let mut last_empty_at: Option<usize> = None;
        while p <= end {
            let Some(m) = self.find(t, p, end) else { break };
            let keep;
            (p, keep) = step_past(&m, &mut last_empty_at);
            if keep {
                out.push(m);
            }
        }
        out
    }

    /// `find_all` of an ordered alternation. A branch's next match stays valid while the search position has not
    /// passed its start (the match at a start does not depend on where the search began), so each branch is
    /// searched again only once the iteration has moved past its last match.
    fn branch_find_all(&self, t: &Text, pos: usize, end: usize) -> Vec<RxMatch> {
        let mut next: Vec<Option<RxMatch>> = self.branches.iter().map(|b| b.find(t, pos, end)).collect();
        let mut out = vec![];
        let mut p = pos;
        let mut last_empty_at: Option<usize> = None;
        while p <= end {
            for (b, slot) in self.branches.iter().zip(next.iter_mut()) {
                if slot.as_ref().is_some_and(|m| m.start < p) {
                    *slot = b.find(t, p, end);
                }
            }
            let Some(m) = next.iter().flatten().min_by_key(|m| m.start).cloned() else { break };
            let keep;
            (p, keep) = step_past(&m, &mut last_empty_at);
            if keep {
                out.push(m);
            }
        }
        out
    }

    /// Whether the rule matches anywhere in `t`.
    pub fn is_match(&self, t: &Text) -> bool {
        self.find(t, 0, t.len()).is_some()
    }

    /// `s` with every match replaced by `rep`.
    pub fn replace_all(&self, s: &str, rep: &str) -> String {
        let t = Text::new(s);
        let mut out = String::new();
        let mut last = 0;
        for m in self.find_all(&t, 0, t.len()) {
            out.push_str(t.sub(last, m.start));
            out.push_str(rep);
            last = m.end;
        }
        out.push_str(t.sub(last, t.len()));
        out
    }

    /// Whether the rule matches all of `s`.
    pub fn is_full_match(&self, s: &str) -> bool {
        let t = Text::new(s);
        self.find_exact(&t, 0, t.len()).is_some()
    }

    /// Whether the rule matches somewhere in `s`.
    pub fn is_match_str(&self, s: &str) -> bool {
        let t = Text::new(s);
        self.find(&t, 0, t.len()).is_some()
    }

    /// Whether the rule matches at the start of `s`.
    pub fn is_match_at_start(&self, s: &str) -> bool {
        let t = Text::new(s);
        self.find_anchored(&t, 0, t.len()).is_some()
    }
}

/// Where `find_all` goes on after the match `m`, and whether it keeps `m`: an empty match at the position of the
/// previous empty one is dropped, and the search moves one character past an empty match.
fn step_past(m: &RxMatch, last_empty_at: &mut Option<usize>) -> (usize, bool) {
    if m.start != m.end {
        return (m.end, true);
    }
    if *last_empty_at == Some(m.start) {
        return (m.start + 1, false);
    }
    *last_empty_at = Some(m.start);
    (m.end + 1, true)
}
