//! Acronym cues ("NIF", "PPS"): the key of an acronym label, its value lengths and checks, and the gap it
//! allows before the value.

use crate::cues::{Cue, Cues, NEG};
use crate::detectors::identity::{digits_only, LazyRx, LazySet, NOT_ID_CUE, TIGHT, TOKEN, UNVERIFIED};
use crate::rule;
use crate::rules;
use crate::text::chars::{self, is_alphabetic, is_digit};
use crate::text::Text;
use crate::util::split_ws;
use openanonymizer_stdnum::custom::{acronym_check_on, acronym_spec};
use openanonymizer_stdnum::Date;
use std::sync::LazyLock;

static ACRO_GAP: LazyRx = rule!("identity.acro_gap");
static LABEL_ONLY: LazyRx = rule!("identity.label_only");
static ACRO_LABEL_END: LazyRx = rule!("identity.acro_label_end");
static COPULA_GAP: LazyRx = rule!("identity.copula_gap");
static LABEL_WORDS: LazyRx = rule!("identity.label_words");
static SYSTEM_ACRONYMS: LazySet = set!("identity.system_acronyms");

/// The type an acronym's own check gives a value: its verified type, `ID_UNVERIFIED` when the check fails, None when
/// there is no acronym with a check.
pub(crate) fn acronym_retype(key: Option<&str>, digits: &str, today: Date) -> Option<String> {
    let key = key?;
    if acronym_check_on(key, digits, today)? {
        // an acronym with a check always has a spec with a type
        Some(acronym_spec(key).and_then(|s| s.typ).expect("acronym spec with a type").to_string())
    } else {
        Some(UNVERIFIED.to_string())
    }
}

fn acronym(text: &Text, s: usize, e: usize) -> bool {
    SYSTEM_ACRONYMS.contains(text.sub(s, e))
}

pub(crate) fn acronym_key(text: &Text, f: &Text, cue: &Cue) -> Option<String> {
    if NOT_ID_CUE.contains(&*cue.kind) {
        return None;
    }
    let raw = text.slice(cue.start, cue.end);
    let letters: Vec<char> = raw.iter().copied().filter(|&c| is_alphabetic(c)).collect();
    let key: String = f.slice(cue.start, cue.end).iter().filter(|&&c| is_alphabetic(c)).collect();
    let nonsp = raw.iter().filter(|&&c| !chars::is_space(c) && c != '.' && c != '-').count();
    if acronym_spec(&key).is_some()
        || (2..=5).contains(&letters.len()) && chars::is_all_upper(&letters) && letters.len() == nonsp
    {
        return Some(key);
    }
    None
}

pub(crate) fn tight_gap(f: &Text, x: usize, a: usize) -> bool {
    ACRO_GAP.find_exact(f, x, a).is_some()
        || a >= x && a - x <= 40 && TIGHT.find_exact(f, x, a).is_some()
        || COPULA_GAP.find_exact(f, x, a).is_some()
}

pub(crate) fn label_gap(f: &Text, x: usize, a: usize) -> bool {
    for m in ACRO_LABEL_END.find_all(f, x, a) {
        if m.end == a && LABEL_WORDS.find_exact(f, x, m.start).is_some() && split_ws(f.sub(x, m.start)).len() <= 4 {
            return true;
        }
    }
    false
}

fn value_at(text: &Text, a: usize, b: Option<usize>) -> String {
    match b {
        Some(b) => text.sub(a, b).to_string(),
        None => TOKEN.find_anchored(text, a, text.len()).map(|m| m.as_str(text).to_string()).unwrap_or_default(),
    }
}

pub(crate) fn acronym_value_fits(text: &Text, f: &Text, cue: &Cue, a: usize, b: Option<usize>) -> bool {
    let key = acronym_key(text, f, cue);
    let spec = key.as_deref().and_then(acronym_spec);
    match spec {
        None => true,
        Some(sp) => sp.lens.contains(&digits_only(&value_at(text, a, b)).chars().count()),
    }
}

pub(crate) fn acronym_gap_ok(text: &Text, f: &Text, cue: &Cue, a: usize, b: Option<usize>, cues: &Cues) -> bool {
    let key = acronym_key(text, f, cue);
    let Some(key) = key else {
        return cue.is(NEG) || LABEL_ONLY.find_exact(f, cue.start, cue.end).is_none() || tight_gap(f, cue.end, a);
    };
    if !acronym_value_fits(text, f, cue, a, b) {
        return false;
    }
    if tight_gap(f, cue.end, a) {
        return true;
    }
    if text.slice(cue.end, a).iter().any(|&c| is_digit(c)) {
        return false;
    }
    let v = value_at(text, a, b);
    let shaped = v.chars().any(is_alphabetic) && v.chars().any(is_digit);
    if acronym_spec(&key).is_some() {
        if let Some(chk) = acronym_check_on(&key, &digits_only(&v), cues.today) {
            return chk;
        }
        return shaped || label_gap(f, cue.end, a);
    }
    shaped || !acronym(text, cue.start, cue.end)
}
