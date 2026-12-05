//! The registry finder: every layout's matches, by start, judged by tier, cue and stamp.

use crate::cues::{Cue, Cues, NEG};
use crate::detectors::identity::acronym::{acronym_key, acronym_retype};
use crate::detectors::identity::binding::{blocked, bound_cue, crosses_field, own_label_before};
use crate::detectors::identity::local::local_type;
use crate::detectors::identity::quantity::{named_after, quantity_after, round_count, timestamp};
use crate::detectors::identity::registry::{self, Clock, Tier};
use crate::detectors::identity::runs::runs;
use crate::detectors::identity::{
    digits_only, LazyRx, LazySet, AFTER_WINDOW, CUE_WINDOW, HINT_WINDOW, LABEL_AFTER, NEG_WINDOW, NOT_ID_CUE,
    SENTENCE_END, UNVERIFIED,
};
use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use std::sync::LazyLock;

static REG_UNIT: LazyRx = rule!("registry.reg_unit");
static ROUND: LazyRx = rule!("registry.round");
static GROUP: LazyRx = rule!("registry.group");
static UNIT_AFTER: LazyRx = rule!("registry.unit_after");
static DOC_NUMBER_KINDS: LazySet = set!("registry.doc_number_kinds");
static SPEAKERS: LazySet = set!("registry.speakers");

struct RegCtx<'a> {
    text: &'a Text,
    cues: &'a Cues,
    blockers: std::cell::OnceCell<Vec<(usize, usize)>>,
}

impl RegCtx<'_> {
    fn blk(&self) -> &Vec<(usize, usize)> {
        self.blockers.get_or_init(|| {
            let mut v = runs(self.text, self.cues);
            v.sort_unstable();
            v
        })
    }
    fn cue(&self, a: usize, b: Option<usize>) -> Option<Cue> {
        self.cues.before(a, CUE_WINDOW)?;
        bound_cue(self.text, self.cues, a, self.blk(), b)
    }
    fn blocked(&self, x: usize, y: usize) -> bool {
        blocked(self.blk(), x, y)
    }
    fn cue_after(&self, a: usize, b: usize) -> bool {
        let Some(cue) = self.cues.after(b, AFTER_WINDOW) else { return false };
        !NOT_ID_CUE.contains(&*cue.kind)
            && SENTENCE_END.find(self.text, b, cue.start).is_none()
            && LABEL_AFTER.find_anchored(self.text, cue.end, self.text.len()).is_none()
            && !crosses_field(self.text, b, cue.start)
            && !self.blocked(b, cue.start)
            && !own_label_before(&self.cues.folded, a)
    }
    fn hint(&self, a: usize, b: usize, cue: Option<&Cue>) -> bool {
        let spans = self.cues.id_hints();
        if spans.is_empty() {
            return false;
        }
        let ends: Vec<usize> = spans.iter().map(|s| s.1).collect();
        if let Some(i) = ends.partition_point(|&p| p <= a).checked_sub(1) {
            let e = ends[i];
            if a - e <= CUE_WINDOW
                && cue.is_none_or(|c| c.end <= e)
                && !crosses_field(self.text, e, a)
                && !self.blocked(e, a)
            {
                return true;
            }
        }
        let starts: Vec<usize> = spans.iter().map(|s| s.0).collect();
        let j = starts.partition_point(|&p| p < b);
        if j < spans.len() {
            let s = spans[j].0;
            return s - b <= HINT_WINDOW
                && SENTENCE_END.find(self.text, b, s).is_none()
                && !crosses_field(self.text, b, s)
                && !self.blocked(b, s);
        }
        false
    }
    fn allowed(&self, a: usize, b: usize, tier: Tier, stamp: bool, bare: bool) -> bool {
        let cue = self.cue(a, Some(b));
        if cue.as_ref().is_some_and(|c| c.is("PHONE")) {
            return false;
        }
        let (staff, other) = self.cues.reg_negs();
        let mut vetoes: Vec<&[usize]> = if bare { vec![staff, other] } else { vec![staff] };
        if tier < Tier::Strong {
            vetoes.push(self.cues.reg_jobs());
        }
        for ends in vetoes {
            let i = ends.partition_point(|&p| p <= a).checked_sub(1);
            if i.is_some_and(|i| a - ends[i] <= NEG_WINDOW && cue.as_ref().is_none_or(|c| c.end <= ends[i])) {
                return false;
            }
        }
        if let Some(c) = &cue {
            if c.is(NEG)
                && (tier < Tier::Strong || a - c.end <= NEG_WINDOW)
                && !SPEAKERS.contains(self.cues.folded.sub(c.start, c.end))
            {
                return false;
            }
        }
        if UNIT_AFTER.find_anchored(self.text, b, self.text.len()).is_some()
            || REG_UNIT.find_anchored(self.text, b, self.text.len()).is_some()
            || bare && ROUND.find(self.text, a, b).is_some()
            || quantity_after(&self.cues.folded, b)
        {
            return false;
        }
        if tier < Tier::Strong && (round_count(self.text.sub(a, b)) || named_after(self.text, self.cues, b)) {
            return false;
        }
        if let Some(c) = &cue {
            if !NOT_ID_CUE.contains(&*c.kind) {
                return true;
            }
        }
        if !stamp && tier >= Tier::Medium {
            return true;
        }
        self.cue_after(a, b) || self.hint(a, b, cue.as_ref())
    }
}

/// Whether `y` is one step from `x`: the same layout (length and separators) with exactly one group of letters and
/// digits different, both digits, and their numbers 1 to 9 apart, as consecutive values in a list.
fn step(x: &str, y: &str) -> bool {
    let (x, y) = (Layout::of(x), Layout::of(y));
    if x.chars != y.chars || x.skeleton != y.skeleton {
        return false;
    }
    let diff: Vec<(&String, &String)> = x.groups.iter().zip(&y.groups).filter(|(p, q)| p != q).collect();
    if diff.len() != 1 || !chars::all_digits((diff[0].0).chars()) || !chars::all_digits((diff[0].1).chars()) {
        return false;
    }
    is_step(number(diff[0].0), number(diff[0].1))
}

/// The value of a digit group as [`step`] compares it (0 when it does not fit an i64).
fn number(group: &str) -> i64 {
    chars::parse_decimal(group).unwrap_or(0)
}

fn is_step(p: i64, q: i64) -> bool {
    (1..=9).contains(&(p - q).abs())
}

/// A candidate's text split as [`step`] reads it.
struct Layout {
    chars: usize,
    /// The text without its groups: the separators, in order.
    skeleton: String,
    groups: Vec<String>,
}

/// What two candidates one [`step`] apart in group `i` share: length, separators, group count, `i` and every
/// other group.
type StepKey<'l> = (usize, &'l str, usize, usize, Vec<&'l str>);

impl Layout {
    fn of(s: &str) -> Layout {
        let t = Text::new(s);
        let groups = GROUP.find_all(&t, 0, t.len()).iter().map(|m| m.as_str(&t).to_string()).collect();
        Layout { chars: t.len(), skeleton: GROUP.replace_all(s, ""), groups }
    }

    fn key_without(&self, i: usize) -> StepKey<'_> {
        let others = self.groups.iter().enumerate().filter(|&(k, _)| k != i).map(|(_, g)| g.as_str()).collect();
        (self.chars, &self.skeleton, self.groups.len(), i, others)
    }
}

/// For every candidate, whether some other candidate is one [`step`] from it. Equal to comparing every pair, in
/// time close to linear: candidates of one layout and group count are keyed by all their groups but one, so a
/// partner must share a key and have a number within 9 of the candidate's. Only candidates of one layout with
/// different group counts (not seen in practice) are compared pair by pair.
fn stepped(text: &Text, cands: &[Cand]) -> Vec<bool> {
    use std::collections::HashMap;
    let layouts: Vec<Layout> = cands.iter().map(|c| Layout::of(text.sub(c.a, c.b))).collect();
    let mut by_layout: HashMap<(usize, &str), Vec<usize>> = HashMap::new();
    for (i, l) in layouts.iter().enumerate() {
        by_layout.entry((l.chars, &l.skeleton)).or_default().push(i);
    }
    // the numbers of the changed group per key, sorted, distinct
    let mut numbers: HashMap<StepKey<'_>, Vec<i64>> = HashMap::new();
    for l in &layouts {
        for (i, g) in l.groups.iter().enumerate().filter(|(_, g)| chars::all_digits(g.chars())) {
            numbers.entry(l.key_without(i)).or_default().push(number(g));
        }
    }
    for v in numbers.values_mut() {
        v.sort_unstable();
        v.dedup();
    }
    let mut out: Vec<bool> = layouts
        .iter()
        .map(|l| {
            l.groups.iter().enumerate().filter(|(_, g)| chars::all_digits(g.chars())).any(|(i, g)| {
                let p = number(g);
                let near = &numbers[&l.key_without(i)];
                let from = near.partition_point(|&q| q < p.saturating_sub(9));
                near[from..].iter().take_while(|&&q| q <= p.saturating_add(9)).any(|&q| is_step(p, q))
            })
        })
        .collect();
    for members in by_layout.values() {
        let n0 = layouts[members[0]].groups.len();
        if members.iter().all(|&i| layouts[i].groups.len() == n0) {
            continue;
        }
        for &i in members {
            if out[i] {
                continue;
            }
            out[i] = members.iter().any(|&j| {
                layouts[j].groups.len() != layouts[i].groups.len()
                    && step(text.sub(cands[i].a, cands[i].b), text.sub(cands[j].a, cands[j].b))
            });
        }
    }
    out
}

struct Cand {
    a: usize,
    b: usize,
    typ: String,
    v: String,
    reason: Reason,
    tier: Tier,
    stamp: bool,
    bare: bool,
}

/// All (start, layout index, end) candidates of the registry layouts, sorted by start, then layout order.
///
/// The scanner starts every candidate at an ASCII digit or capital (`[0-9A-Z]`): a layout that opens with `\d`
/// still needs an ASCII first digit, while its later digits may be of any script.
fn reg_scan(text: &Text) -> Vec<(usize, usize, usize)> {
    // (a, spec index (bare = SPECS.len()), b)
    let mut hits = vec![];
    let all: Vec<&Rx> = registry::SPECS.iter().map(|s| &s.rx).chain(std::iter::once(&*registry::BARE)).collect();
    for (k, rx) in all.iter().enumerate() {
        let mut p = 0;
        while p <= text.len() {
            let Some(m) = rx.find(text, p, text.len()) else { break };
            if matches!(text.ch(m.start), '0'..='9' | 'A'..='Z') {
                hits.push((m.start, k, m.end));
            }
            p = m.start + 1;
        }
    }
    hits.sort_unstable();
    hits
}

/// The values of `text` that match a national identifier layout and pass its check (or, for some layouts, have
/// its exact shape), when their evidence tier and context allow them.
pub fn registry_ids(text: &Text, cues: &Cues) -> Vec<Match> {
    let clock = Clock { today: cues.today };
    let cands: Vec<Cand> =
        reg_scan(text).into_iter().filter_map(|(a, k, b)| candidate(text, cues, &clock, a, k, b)).collect();
    crate::observe::count("registry_candidates", cands.len());
    if cands.is_empty() {
        return vec![];
    }
    let ctx = RegCtx { text, cues, blockers: std::cell::OnceCell::new() };
    let near = std::cell::OnceCell::new();
    let mut out = vec![];
    for (i, cand) in cands.iter().enumerate() {
        let (a, b) = (cand.a, cand.b);
        // a medium-tier value one step from another candidate is part of a numbered sequence
        let stamp = cand.stamp
            || (cand.tier == Tier::Medium && cands.len() > 1 && near.get_or_init(|| stepped(text, &cands))[i]);
        let tier =
            if cues.strict() && cand.reason == Reason::Checksum { cand.tier.max(Tier::Medium) } else { cand.tier };
        if ctx.allowed(a, b, tier, stamp, cand.bare) {
            let kind = finding_kind(&ctx, cand, tier);
            let reason = if kind == UNVERIFIED { Reason::Context } else { cand.reason };
            out.push(Match::new(a, b, kind, cand.v.clone(), reason));
        }
    }
    out
}

/// The candidate for layout `k` (the bare layout when `k` is the number of layouts) matched at `a..b`, if it
/// passes the layout's check or has its shape, and is not a timestamp.
fn candidate(text: &Text, cues: &Cues, clock: &Clock, a: usize, k: usize, b: usize) -> Option<Cand> {
    let raw = text.sub(a, b);
    if timestamp(text, a, b) {
        return None;
    }
    let Some(spec) = registry::SPECS.get(k) else {
        let (spec, stamp) = registry::bare_match(raw, clock)?;
        let typ = spec.typ.to_string();
        return Some(Cand {
            a,
            b,
            typ,
            v: raw.to_string(),
            reason: Reason::Checksum,
            tier: spec.tier,
            stamp,
            bare: true,
        });
    };
    let v = registry::compact(raw);
    let (reason, tier, typ) = if registry::spec_validate(&spec.typ, &v, raw, cues.today) {
        (Reason::Checksum, spec.tier, spec.typ.clone())
    } else if spec.has_shape && registry::spec_shape(&spec.typ, &v) {
        (Reason::Shape, spec.shape_tier, spec.shape_type.clone().unwrap_or(spec.typ.clone()))
    } else {
        return None;
    };
    let stamp = spec.stamp != registry::Stamp::None && clock.stamp(spec.stamp, &v);
    Some(Cand { a, b, typ, v, reason, tier, stamp, bare: false })
}

/// The type of an allowed candidate: a document-number cue's kind, the local type a cue implies, or the type an
/// acronym label gives it.
fn finding_kind(ctx: &RegCtx<'_>, cand: &Cand, tier: Tier) -> String {
    let (text, cues) = (ctx.text, ctx.cues);
    let mut kind = cand.typ.clone();
    let cue = if tier < Tier::Strong { ctx.cue(cand.a, Some(cand.b)) } else { None };
    if let Some(c) = &cue {
        if DOC_NUMBER_KINDS.contains(&*c.kind) {
            kind = c.kind.to_string();
        } else {
            kind = local_type(&cues.folded, Some(c), &cand.v, &kind, cues);
        }
    }
    let key = cue.as_ref().and_then(|c| acronym_key(text, &cues.folded, c));
    if let Some(retyped) = acronym_retype(key.as_deref(), &digits_only(&cand.v), cues.today) {
        kind = retyped;
    }
    kind
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Redactor;

    /// Candidates for every `|`-separated piece of `s`.
    fn cands_of(s: &str) -> (Text, Vec<Cand>) {
        let text = Text::new(s);
        let mut cands = vec![];
        let mut a = 0;
        for piece in s.split('|') {
            let b = a + piece.chars().count();
            let c = Cand {
                a,
                b,
                typ: String::new(),
                v: String::new(),
                reason: Reason::Shape,
                tier: Tier::Medium,
                stamp: false,
                bare: false,
            };
            cands.push(c);
            a = b + 1;
        }
        (text, cands)
    }

    #[test]
    fn the_keyed_step_check_equals_comparing_every_pair() {
        for s in [
            "1234 5678|1234 5679|1234 5690|9999 5678",
            "AB 12 34|AB 12 43|AB 13 34|AC 12 35",
            "100-20|100-11|109-20|110-20",
            "12--3|1-2-3|12--4|1-2-4",
            "0012|0021|0013|0012",
            "99999999999999999999 1|99999999999999999998 1|0 1",
            "1|2|1|11|12",
        ] {
            let (t, cands) = cands_of(s);
            let pairwise: Vec<bool> = cands
                .iter()
                .map(|x| cands.iter().any(|c| c.a != x.a && step(t.sub(x.a, x.b), t.sub(c.a, c.b))))
                .collect();
            assert_eq!(stepped(&t, &cands), pairwise, "{s}");
        }
    }

    #[test]
    fn a_layout_starts_at_an_ascii_digit_or_capital() {
        let kinds = |s: &str| {
            Redactor::new()
                .analyze(s)
                .unwrap()
                .matches
                .into_iter()
                .map(|m| (m.start, m.end, m.kind))
                .collect::<Vec<_>>()
        };
        // mathematical bold digits are decimal digits, but no registry value starts at one
        assert!(
            kinds("BSN \u{1d7cf}\u{1d7d0}\u{1d7d1}\u{1d7d2}\u{1d7d3}\u{1d7d4}\u{1d7d5}\u{1d7d6}\u{1d7d0}").is_empty()
        );
        assert_eq!(
            kinds("BSN 1\u{1d7d0}\u{1d7d1}\u{1d7d2}\u{1d7d3}\u{1d7d4}\u{1d7d5}\u{1d7d6}\u{1d7d0}"),
            [(4, 13, "NL_BSN".to_owned())]
        );
    }
}
