//! Candidate value runs: identifier-looking tokens and the separators between them.

use crate::cues::Cues;
use crate::detectors::identity::{LazySet, TOKEN};
use crate::rules;
use crate::text::chars::{self, is_digit};
use crate::text::Text;
use std::sync::LazyLock;

static GAP: LazySet = set!("identity.gap");

/// Identifier-looking token runs: tokens with a digit, plus short all-caps tokens, one separator apart.
pub fn runs(text: &Text, cues: &Cues) -> Vec<(usize, usize)> {
    if let Some(r) = cues.runs.get() {
        return r.clone();
    }
    let mut out: Vec<(usize, usize)> = vec![];
    let mut cur: Vec<(usize, usize, bool)> = vec![];
    let flush = |cur: &mut Vec<(usize, usize, bool)>, out: &mut Vec<(usize, usize)>| {
        let mut toks: Vec<(usize, usize, bool)> = std::mem::take(cur);
        while !toks.is_empty() && !toks[0].2 && toks[0].1 - toks[0].0 > 4 {
            toks.remove(0);
        }
        while let Some(&l) = toks.last() {
            if !l.2 && (l.1 - l.0 > 3 || !text.ch(l.0).is_ascii()) {
                toks.pop();
            } else {
                break;
            }
        }
        if !toks.is_empty() && toks.iter().any(|t| t.2) {
            let (mut a, b) = (toks[0].0, toks[toks.len() - 1].1);
            if a > 0 && text.ch(a - 1) == '+' {
                a -= 1;
            }
            out.push((a, b));
        }
    };
    for m in TOKEN.find_all(text, 0, text.len()) {
        let w = text.slice(m.start, m.end);
        let has_digit = w.iter().any(|&c| is_digit(c));
        let idish = (has_digit || chars::is_all_upper(w) && w.len() <= 4) && !cues.covers(m.start, m.end);
        if !cur.is_empty() {
            let le = cur[cur.len() - 1].1;
            if !(idish && m.start - le == 1 && GAP.contains(&text.ch(le).to_string())) {
                flush(&mut cur, &mut out);
            }
        }
        if idish {
            cur.push((m.start, m.end, has_digit));
        }
    }
    flush(&mut cur, &mut out);
    let _ = cues.runs.set(out.clone());
    out
}
