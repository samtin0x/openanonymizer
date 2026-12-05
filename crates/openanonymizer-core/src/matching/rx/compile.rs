//! Compiling a rule: its regex, the checks of its lookarounds, its fast paths and its backtracking fallback.

use super::super::cache::Regex;
use super::super::charset::{CharSet, DIGIT};
use super::super::spec::RuleSpec;
use super::prefixes::PrefixGate;
use super::{Ahead, Backtrack, Before, Fast, GroupNames, Rx, Simple, StartChecks, Tail, BODY};
use crate::error::Error;
use crate::text::Text;
use regex_syntax::hir::{Hir, HirKind, Look};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub(super) fn build_fancy(pat: &str) -> Result<fancy_regex::Regex, String> {
    fancy_regex::RegexBuilder::new(pat)
        .backtrack_limit(crate::engine::limits::BACKTRACK_LIMIT)
        .delegate_size_limit(256 << 20)
        .delegate_dfa_size_limit(64 << 20)
        .build()
        .map_err(|e| format!("{e}"))
}

pub(super) fn parse_hir(pat: &str) -> Result<Hir, String> {
    regex_syntax::ParserBuilder::new().utf8(true).unicode(true).build().parse(pat).map_err(|e| format!("{e}"))
}

pub(super) fn flag(ignore_case: bool) -> &'static str {
    if ignore_case {
        "(?i)"
    } else {
        ""
    }
}

/// The capture groups of a pattern in order, by name (None: unnamed), excluding the body group.
fn hir_groups(hir: &Hir, out: &mut Vec<Option<String>>) {
    match hir.kind() {
        HirKind::Capture(c) => {
            if c.name.as_deref() != Some(BODY) {
                out.push(c.name.as_ref().map(ToString::to_string));
            }
            hir_groups(&c.sub, out);
        }
        HirKind::Repetition(r) => hir_groups(&r.sub, out),
        HirKind::Concat(v) | HirKind::Alternation(v) => v.iter().for_each(|x| hir_groups(x, out)),
        _ => {}
    }
}

/// The capture groups of a backtracking pattern in order (an escape- and class-aware scan of its syntax), and
/// whether it has a backreference.
pub(super) fn scan_groups(pat: &str) -> (Vec<Option<String>>, bool) {
    let c: Vec<char> = pat.chars().collect();
    let (mut out, mut backref) = (vec![], false);
    let (mut i, mut class_depth) = (0, 0usize);
    while i < c.len() {
        match c[i] {
            '\\' => {
                if class_depth == 0 && c.get(i + 1).is_some_and(|d| ('1'..='9').contains(d)) {
                    backref = true;
                }
                i += 2;
                continue;
            }
            '[' => {
                class_depth += 1;
                // a ']' right after '[' or '[^' is a literal
                if c.get(i + 1) == Some(&'^') {
                    i += 1;
                }
                if c.get(i + 1) == Some(&']') {
                    i += 1;
                }
            }
            ']' if class_depth > 0 => class_depth -= 1,
            '(' if class_depth == 0 => {
                let rest: String = c[i + 1..c.len().min(i + 4)].iter().collect();
                if rest.starts_with("?P<")
                    || (rest.starts_with("?<") && !rest.starts_with("?<=") && !rest.starts_with("?<!"))
                {
                    let from = i + if rest.starts_with("?P<") { 4 } else { 3 };
                    let name: String = c[from..].iter().take_while(|&&x| x != '>').collect();
                    out.push(Some(name));
                } else if rest.starts_with("?P=") {
                    backref = true;
                } else if !rest.starts_with('?') {
                    out.push(None);
                }
            }
            _ => {}
        }
        i += 1;
    }
    (out, backref)
}

/// A lower bound on the longest run of consecutive `\d` characters in any match: consecutive mandatory items of
/// the top-level sequence whose characters are all digits (zero-width assertions do not break a run).
pub(super) fn min_digit_run(hir: &Hir) -> usize {
    let items: &[Hir] = match hir.kind() {
        HirKind::Concat(v) => v,
        _ => std::slice::from_ref(hir),
    };
    let digits = |h: &Hir| CharSet::of_hir(h).is_some_and(|c| !c.is_empty() && c.subset_of(&DIGIT));
    let (mut best, mut run) = (0usize, 0usize);
    for it in items {
        match it.kind() {
            HirKind::Look(_) => {}
            HirKind::Literal(l) => {
                for ch in String::from_utf8_lossy(&l.0).chars() {
                    if DIGIT.has(ch) {
                        run += 1;
                    } else {
                        run = 0;
                    }
                    best = best.max(run);
                }
            }
            HirKind::Class(_) if digits(it) => run += 1,
            HirKind::Repetition(r) if digits(&r.sub) => {
                if r.min == 0 {
                    run = 0;
                } else {
                    run += r.min as usize;
                }
            }
            _ => run = 0,
        }
        best = best.max(run);
    }
    best
}

/// The one-character classes of a HIR node: a class or literal, or a sequence of them (with bounded repetitions).
fn hir_seq(hir: &Hir, out: &mut Vec<CharSet>) -> bool {
    match hir.kind() {
        HirKind::Literal(l) => match std::str::from_utf8(&l.0) {
            Ok(s) => {
                for ch in s.chars() {
                    let mut b = [0u8; 4];
                    let lit = Hir::literal(ch.encode_utf8(&mut b).as_bytes());
                    out.extend(CharSet::of_hir(&lit));
                }
                true
            }
            Err(_) => false,
        },
        HirKind::Class(_) => CharSet::of_hir(hir).map(|c| out.push(c)).is_some(),
        HirKind::Repetition(r) if Some(r.min) == r.max && r.min <= 16 => match CharSet::of_hir(&r.sub) {
            Some(c) => {
                out.extend(std::iter::repeat_n(c, r.min as usize));
                true
            }
            None => false,
        },
        HirKind::Concat(v) => v.iter().all(|x| hir_seq(x, out)),
        _ => false,
    }
}

fn simple_of(hir: &Hir) -> Option<Simple> {
    if let HirKind::Repetition(r) = hir.kind() {
        if r.min >= 1 && r.max.is_none() && r.greedy {
            if let Some(set) = CharSet::of_hir(&r.sub) {
                return Some(Simple::Run { set, min: r.min as usize });
            }
        }
    }
    let mut seq = vec![];
    (hir_seq(hir, &mut seq) && !seq.is_empty()).then_some(Simple::Seq(seq))
}

/// Whether `tail` (a rule's `followed_by`) is one class, or one class or the end of the text.
fn one_char_tail(tail: &Hir) -> Option<bool> {
    match tail.kind() {
        HirKind::Class(_) => Some(false),
        HirKind::Literal(l) if std::str::from_utf8(&l.0).is_ok_and(|s| s.chars().count() == 1) => Some(false),
        HirKind::Alternation(v) if v.len() == 2 => {
            let is_end = |h: &Hir| matches!(h.kind(), HirKind::Look(Look::End));
            (one_char_tail(&v[0]) == Some(false) && is_end(&v[1])).then_some(true)
        }
        _ => None,
    }
}

fn lb_ascii(rx: &Rx, width: usize) -> Option<[bool; 128]> {
    if width != 1 || rx.fast.is_none() || rx.backtrack.is_some() {
        return None;
    }
    let mut tab = [false; 128];
    for (c, slot) in (0u8..).zip(tab.iter_mut()) {
        let t = Text::new(&char::from(c).to_string());
        *slot = rx.find_exact(&t, 0, 1).is_some();
    }
    Some(tab)
}

/// The family compiles of the variants built on first use are timed under.
const LAZY: &str = "lazy variants";

/// A nested rule (a lookaround's own pattern).
fn nested(spec: &RuleSpec) -> Result<Box<Rx>, String> {
    Rx::build(spec, String::new()).map(Box::new)
}

impl StartChecks {
    fn of(spec: &RuleSpec) -> Result<StartChecks, String> {
        let mut starts = StartChecks::default();
        for b in &spec.before {
            let rx = nested(&RuleSpec {
                regex: Some(b.regex.clone()),
                ignore_case: spec.ignore_case,
                ..RuleSpec::default()
            })?;
            let ascii = lb_ascii(&rx, b.width);
            starts.before.push(Before { at: b.at, width: b.width, negate: b.negate, rx, ascii });
        }
        for a in &spec.at_start {
            starts.ahead.push(Ahead { at: a.at, negate: a.negate, rx: nested(&a.rule)? });
        }
        Ok(starts)
    }
}

impl Fast {
    /// The regex engine's part of a rule whose regex is `body`.
    fn of(spec: &RuleSpec, body: &str) -> Result<Fast, String> {
        let flag = flag(spec.ignore_case);
        let mut after = vec![];
        for a in &spec.after {
            after.push(Ahead { at: 0, negate: a.negate, rx: nested(&a.rule)? });
        }
        if !after.is_empty() && spec.backtrack.is_none() {
            return Err("end checks need a backtracking fallback".into());
        }
        let full = Some(Regex::new(format!("{flag}(?:{body})\\z"), LAZY));
        let (pat, tail, full) = match &spec.followed_by {
            None => (format!("{flag}{body}"), Tail::None, full),
            Some(t) => {
                let pat = format!("{flag}(?P<{BODY}>{body})(?:{t})");
                match one_char_tail(&parse_hir(&format!("{flag}{t}"))?) {
                    Some(false) => (pat, Tail::OneChar { or_end: false }, None),
                    Some(true) => (pat, Tail::OneChar { or_end: true }, full),
                    None => {
                        let check = Box::new(Regex::new(format!("{flag}(?:{t})"), LAZY));
                        (pat, Tail::General { check }, full)
                    }
                }
            }
        };
        let scan_first = match &spec.scan_starts {
            Some(c) => Some(CharSet::parse(c, spec.ignore_case).ok_or("scan_starts is not a class")?),
            None => None,
        };
        let scan_gate = scan_first.as_ref().and_then(|_| PrefixGate::of(spec));
        let re = Regex::new(pat, crate::observe::family());
        Ok(Fast { re, full, tail, scan_first, scan_gate, after })
    }

    /// Whether the reported match is the body group (the rule consumes what follows it).
    pub(super) fn body_group(&self) -> bool {
        !matches!(self.tail, Tail::None)
    }
}

impl Backtrack {
    fn of(spec: &RuleSpec) -> Option<Backtrack> {
        let flag = flag(spec.ignore_case);
        spec.backtrack.as_ref().map(|src| Backtrack {
            src: format!("(?:{flag}{src})"),
            gate_anchored: true,
            search: OnceLock::new(),
            anchored: OnceLock::new(),
            full: OnceLock::new(),
            pre: spec.prefilter.as_ref().map(|p| Regex::new(format!("{flag}{p}"), LAZY)),
        })
    }

    pub(super) fn search(&self) -> &fancy_regex::Regex {
        self.search.get_or_init(|| {
            crate::observe::timed_compile(LAZY, || build_fancy(&self.src).expect("backtracking pattern"))
        })
    }
    pub(super) fn anchored(&self) -> &fancy_regex::Regex {
        self.anchored.get_or_init(|| {
            crate::observe::timed_compile(LAZY, || {
                build_fancy(&format!("\\G{}", self.src)).expect("backtracking pattern")
            })
        })
    }
    pub(super) fn full(&self) -> &fancy_regex::Regex {
        self.full.get_or_init(|| {
            crate::observe::timed_compile(LAZY, || {
                build_fancy(&format!("\\G{}\\z", self.src)).expect("backtracking pattern")
            })
        })
    }
    /// The prefilter for an anchored (or unanchored) search, when it has one whose engine builds.
    pub(super) fn pre(&self, anchored: bool) -> Option<&Regex> {
        self.pre.as_ref().filter(|p| p.builds(anchored))
    }
}

impl Rx {
    /// Compile a plain Rust regex (no lookarounds, case-sensitive).
    ///
    /// # Panics
    ///
    /// If the pattern does not compile.
    #[must_use]
    pub fn new(regex: &str) -> Rx {
        Rx::from_spec(&RuleSpec::regex(regex))
    }

    /// Compile a rule.
    ///
    /// # Panics
    ///
    /// If the rule does not compile ([`Rx::try_from_spec`] reports it as an error).
    #[must_use]
    pub fn from_spec(spec: &RuleSpec) -> Rx {
        Rx::try_from_spec(spec).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Compile a rule, or report why it does not compile.
    ///
    /// # Errors
    ///
    /// [`Error::Pattern`] when the rule is inconsistent or its regex does not parse. The regex engines are built on
    /// first use (the engine of anchored matches and the one of searches, the full-match regex, the backtracking
    /// engine's patterns and its prefilter): a failure there, such as an NFA over its size limit, panics on first
    /// use. [`Rx::validate`] builds them now and reports the error.
    pub fn try_from_spec(spec: &RuleSpec) -> Result<Rx, Error> {
        crate::observe::timed_compile(crate::observe::family(), || Rx::compile(spec))
    }

    fn compile(spec: &RuleSpec) -> Result<Rx, Error> {
        let name = spec.regex.clone().or_else(|| spec.backtrack.clone()).unwrap_or_default();
        let err = |message: String| Error::Pattern { name: name.clone(), message };
        Rx::build(spec, name.clone()).map_err(err)
    }

    /// A rule that matches nothing by itself: `never`, or the shell of an ordered alternation.
    fn empty(pattern: String, branches: Vec<Rx>) -> Rx {
        Rx {
            pattern,
            min_digit_run: 0,
            simple: None,
            starts: StartChecks::default(),
            fast: None,
            backtrack: None,
            ngroups: 0,
            group_names: None,
            branches,
        }
    }

    fn build(spec: &RuleSpec, pattern: String) -> Result<Rx, String> {
        if !spec.any_of.is_empty() {
            if *spec != (RuleSpec { any_of: spec.any_of.clone(), ..RuleSpec::default() }) {
                return Err("a rule with branches (any_of) has no other field".into());
            }
            let branches = spec
                .any_of
                .iter()
                .map(|b| Rx::build(b, b.regex.clone().or_else(|| b.backtrack.clone()).unwrap_or_default()))
                .collect::<Result<Vec<_>, _>>()?;
            let pattern = branches.iter().map(|b| b.pattern.as_str()).collect::<Vec<_>>().join(" | ");
            return Ok(Rx::empty(pattern, branches));
        }
        if spec.never {
            return Ok(Rx::empty(pattern, vec![]));
        }
        let starts = StartChecks::of(spec)?;
        let backtrack = Backtrack::of(spec);
        let (groups, min_digit_run, simple, fast) = match &spec.regex {
            Some(body) => {
                let hir = parse_hir(&format!("{}{body}", flag(spec.ignore_case)))?;
                let mut groups = vec![];
                hir_groups(&hir, &mut groups);
                let checks_free = spec.before.is_empty()
                    && spec.at_start.is_empty()
                    && spec.followed_by.is_none()
                    && spec.after.is_empty()
                    && spec.backtrack.is_none();
                let simple = if groups.is_empty() && checks_free { simple_of(&hir) } else { None };
                (groups, min_digit_run(&hir), simple, Some(Fast::of(spec, body)?))
            }
            None => {
                let bt = spec.backtrack.as_ref().ok_or("a rule needs a regex or a backtracking pattern")?;
                let run = match &spec.prefilter {
                    Some(p) => min_digit_run(&parse_hir(&format!("{}{p}", flag(spec.ignore_case)))?),
                    None => 0,
                };
                (scan_groups(bt).0, run, None, None)
            }
        };
        let names: HashMap<String, usize> =
            groups.iter().enumerate().filter_map(|(k, n)| n.clone().map(|n| (n, k + 1))).collect();
        Ok(Rx {
            pattern,
            min_digit_run,
            simple,
            starts,
            fast,
            backtrack,
            ngroups: groups.len(),
            group_names: if names.is_empty() { None } else { Some(Arc::new(GroupNames { names, list: groups })) },
            branches: vec![],
        })
    }

    /// Build the regex engine of anchored matches now, for a rule that is only ever matched anchored (otherwise it
    /// is built on first use).
    pub fn prepare_anchored(&self) {
        if let Some(f) = &self.fast {
            f.re.prepare_anchored();
        }
        for b in &self.branches {
            b.prepare_anchored();
        }
    }

    /// The index of the group called `name`.
    pub fn group_index(&self, name: &str) -> Option<usize> {
        self.group_names.as_ref()?.names.get(name).copied()
    }

    /// "regex" (the regex engine alone), "regex+checks" (end checks in code with a backtracking fallback),
    /// "backtrack" (the backtracking engine at the prefilter's starts).
    pub fn engine(&self) -> &'static str {
        if !self.branches.is_empty() {
            // the slowest engine of any branch
            let engines: Vec<&str> = self.branches.iter().map(Rx::engine).collect();
            return ["backtrack", "regex+checks"].into_iter().find(|e| engines.contains(e)).unwrap_or("regex");
        }
        match (&self.fast, &self.backtrack) {
            (Some(_), None) => "regex",
            (Some(_), Some(_)) => "regex+checks",
            _ => "backtrack",
        }
    }

    /// Build every engine built on first use (the pattern self-test): both engines of the regex, the full-match
    /// regex, the backtracking engine's patterns and its prefilter, here and in the nested checks.
    ///
    /// # Errors
    ///
    /// [`Error::Pattern`] for the first variant that does not compile.
    pub fn validate(&self) -> Result<(), Error> {
        let err = |message| Error::Pattern { name: self.pattern.clone(), message };
        if let Some(f) = &self.fast {
            f.re.validate().map_err(err)?;
            if let Some(full) = &f.full {
                full.validate().map_err(err)?;
            }
            if let Tail::General { check } = &f.tail {
                check.validate().map_err(err)?;
            }
        }
        if let Some(bt) = &self.backtrack {
            build_fancy(&bt.src).map_err(err)?;
            build_fancy(&format!("\\G{}", bt.src)).map_err(err)?;
            build_fancy(&format!("\\G{}\\z", bt.src)).map_err(err)?;
            if let Some(pre) = &bt.pre {
                pre.validate().map_err(err)?;
            }
        }
        for b in &self.branches {
            b.validate()?;
        }
        let nested = self.starts.before.iter().map(|b| &b.rx).chain(self.starts.ahead.iter().map(|a| &a.rx));
        let nested = nested.chain(self.fast.iter().flat_map(|f| f.after.iter().map(|a| &a.rx)));
        for rx in nested {
            rx.validate()?;
        }
        Ok(())
    }
}
