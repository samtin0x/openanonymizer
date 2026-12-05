//! The cue dispatch: per first character, one merged pattern of every cue that starts with it, and the tables
//! built from them.

use super::gate::PrefixGate;
use crate::matching::{RuleSpec, Rx, RxMatch};
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

#[derive(Debug)]
pub struct Dispatch {
    pats: HashMap<char, RuleSpec>,
    rx: HashMap<char, OnceLock<Rx>>,
    /// Starts are key characters after a non-alphanumeric one (or at the text start), not every key character.
    word_start: bool,
    ascii: [bool; 128],
    /// prefix gate: an anchored literal check at a start before its pattern runs. Every match of the pattern for
    /// key character c starts with one of its prefixes (or with c itself when no finite prefix set is known), so a
    /// start where no prefix occurs cannot match: exact, and most word starts are rejected here.
    gate: Option<PrefixGate>,
}

impl Dispatch {
    /// The dispatch of one script table (`word_start` and a `rule` per key character); `label` names it in panics.
    pub(crate) fn from_table(label: &str, v: &toml::Value) -> Dispatch {
        let table: DispatchTable = v.clone().try_into().unwrap_or_else(|e| panic!("{label}: {e}"));
        let mut pats = HashMap::new();
        let mut rx = HashMap::new();
        for (c, p) in table.rule {
            let ch = c.chars().next().unwrap_or_else(|| panic!("{label}: empty key"));
            pats.insert(ch, p);
            rx.insert(ch, OnceLock::new());
        }
        let mut ascii = [false; 128];
        for c in pats.keys() {
            if (*c as u32) < 128 {
                ascii[*c as usize] = true;
            }
        }
        let gate = PrefixGate::build(&pats);
        // the tables are static: a build failure (a DFA size limit after a table change) would only cost speed,
        // since the fallback passes every start, so tests fail loudly instead of losing the gate unnoticed
        debug_assert!(gate.is_some(), "the cue-dispatch prefix gate does not build");
        Dispatch { pats, rx, word_start: table.word_start, ascii, gate }
    }

    /// Compile every per-character pattern and its engine now (otherwise on first use).
    pub fn warm_up(&self) {
        for c in self.keys() {
            self.prepare(c);
        }
    }

    /// The key characters of the per-character patterns.
    fn keys(&self) -> impl Iterator<Item = char> + '_ {
        self.pats.keys().copied()
    }

    /// Compile the pattern of key character `c` and its engine now (otherwise on first use): the dispatch only
    /// ever matches it anchored.
    fn prepare(&self, c: char) {
        if let Some(rx) = self.rx_for(c) {
            rx.prepare_anchored();
        }
    }

    fn rx_for(&self, c: char) -> Option<&Rx> {
        let cell = self.rx.get(&c)?;
        // the prefix gate has already filtered the starts: the anchored prefilter check would repeat it
        let compile = || Rx::from_spec(&self.pats[&c]).without_anchored_prefilter();
        Some(cell.get_or_init(|| crate::observe::in_family("cue dispatch", compile)))
    }

    fn starts(&self, folded: &Text, a: usize, b: usize) -> Vec<usize> {
        let ch = folded.chars();
        if let (Some(gate), true) = (&self.gate, a == 0 && b >= folded.len()) {
            // whole text: one overlapping literal scan finds every start where some prefix occurs (the anchored
            // gate's positive set), then the key / word-start conditions as below
            let mut found = gate.starts(folded);
            found.retain(|&i| {
                let c = ch[i];
                let key = if (c as u32) < 128 { self.ascii[c as usize] } else { self.rx.contains_key(&c) };
                key && (!self.word_start || i == 0 || !chars::is_alphanumeric(ch[i - 1]))
            });
            return found;
        }
        (a..b.min(folded.len()))
            .filter(|&i| {
                let c = ch[i];
                let key = if (c as u32) < 128 { self.ascii[c as usize] } else { self.rx.contains_key(&c) };
                key && (!self.word_start || i == 0 || !chars::is_alphanumeric(ch[i - 1])) && self.gate_ok(folded, i)
            })
            .collect()
    }

    #[inline]
    fn gate_ok(&self, f: &Text, i: usize) -> bool {
        self.gate.as_ref().is_none_or(|g| g.allows(f, i))
    }

    /// Every non-overlapping cue match in `f`, left to right.
    pub fn find_all(&self, f: &Text) -> Vec<RxMatch> {
        let mut out = vec![];
        let mut pos = 0usize;
        if self.rx.is_empty() {
            return out;
        }
        for i in self.starts(f, 0, f.len()) {
            if i < pos {
                continue;
            }
            let Some(rx) = self.rx_for(f.ch(i)) else { continue };
            if let Some(mut m) = rx.find_anchored(f, i, f.len()) {
                if m.last_named_group().is_some_and(|g| g.starts_with("CARD__") || g.starts_with("IBAN__")) {
                    for st2 in self.starts(f, i + 1, m.end) {
                        if let Some(rx2) = self.rx_for(f.ch(st2)) {
                            if let Some(m2) = rx2.find_anchored(f, st2, f.len()) {
                                if m2.end > m.end {
                                    m = m2;
                                    break;
                                }
                            }
                        }
                    }
                }
                pos = m.end;
                out.push(m);
            }
        }
        out
    }
}

#[derive(Debug)]
pub(super) struct Hints {
    latin: Dispatch,
    cyr: Dispatch,
    other: Dispatch,
}

impl Hints {
    /// The Latin-script matches, then the Cyrillic and the other-script ones when the text has those scripts.
    pub(crate) fn find_all(&self, f: &Text, cyr: bool, other: bool) -> Vec<RxMatch> {
        let mut out = self.latin.find_all(f);
        if cyr {
            out.extend(self.cyr.find_all(f));
        }
        if other {
            out.extend(self.other.find_all(f));
        }
        out
    }
}

/// One script's table of a dispatch (`[name.script]` of `rules/cue_dispatch.toml` and the other dispatch tables).
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DispatchTable {
    /// Starts are key characters after a non-alphanumeric one (or at the start of the text).
    word_start: bool,
    /// key character -> the pattern of every cue that starts with it
    #[serde(default)]
    rule: HashMap<String, RuleSpec>,
}

fn hints(name: &str) -> Hints {
    let v = &rules::file("cue_dispatch").table[name];
    Hints {
        latin: Dispatch::from_table(&format!("cue_dispatch.{name}.latin"), &v["latin"]),
        cyr: Dispatch::from_table(&format!("cue_dispatch.{name}.cyr"), &v["cyr"]),
        other: Dispatch::from_table(&format!("cue_dispatch.{name}.other"), &v["other"]),
    }
}

pub(crate) static NEW: LazyLock<Hints> = LazyLock::new(|| hints("new"));
pub(crate) static REG_STAFF: LazyLock<Hints> = LazyLock::new(|| hints("reg_staff"));
pub(crate) static REG_OTHER: LazyLock<Hints> = LazyLock::new(|| hints("reg_other"));
pub(crate) static REG_JOB: LazyLock<Hints> = LazyLock::new(|| hints("reg_job"));
pub(crate) static ID_HINT: LazyLock<Hints> = LazyLock::new(|| hints("id_hint"));
pub(crate) static CALL: LazyLock<Hints> = LazyLock::new(|| hints("call"));
pub(crate) static ID_NUMBER: LazyLock<Hints> = LazyLock::new(|| hints("id_number"));
pub(crate) static PHONE_HINT: LazyLock<Hints> = LazyLock::new(|| hints("hint"));
pub(crate) static PHONE_NEG: LazyLock<Hints> = LazyLock::new(|| hints("pneg"));

/// Compile all cue tables now (a long-running process pays this once at start instead of on first use). With the
/// `parallel` feature the patterns compile on all cores; compiling creates no per-thread search state.
pub fn warm_up() {
    super::hints::warm_up();
    let tables =
        [&*NEW, &*REG_STAFF, &*REG_OTHER, &*REG_JOB, &*ID_HINT, &*CALL, &*ID_NUMBER, &*PHONE_HINT, &*PHONE_NEG];
    let patterns: Vec<(&Dispatch, char)> =
        tables.iter().flat_map(|h| [&h.latin, &h.cyr, &h.other]).flat_map(|d| d.keys().map(move |c| (d, c))).collect();
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        patterns.par_iter().for_each(|&(d, c)| d.prepare(c));
    }
    #[cfg(not(feature = "parallel"))]
    for &(d, c) in &patterns {
        d.prepare(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every dispatch table builds its literal-prefix gate (without it, extraction is exact but much slower).
    #[test]
    fn every_dispatch_has_its_prefix_gate() {
        for h in [&*NEW, &*REG_STAFF, &*REG_OTHER, &*REG_JOB, &*ID_HINT, &*CALL, &*ID_NUMBER, &*PHONE_HINT, &*PHONE_NEG]
        {
            for d in [&h.latin, &h.cyr, &h.other] {
                assert!(d.gate.is_some());
            }
        }
    }
}
