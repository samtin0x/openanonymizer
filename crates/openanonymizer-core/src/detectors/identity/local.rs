//! The country of a cued value: the language of its cue picks the national type of a generic identifier.

use crate::cues::{Cue, Cues, CUES};
use crate::detectors::identity::registry;
use crate::detectors::identity::{digits_only, NOT_ID_CUE};
use crate::matching::{RuleSpec, Rx};
use crate::rules;
use crate::text::Text;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static LANG_COUNTRIES: LazyLock<HashMap<String, HashSet<String>>> =
    LazyLock::new(|| rules::words("identity.lang_countries"));
static TYPE_COUNTRIES: LazyLock<HashMap<String, HashSet<String>>> =
    LazyLock::new(|| rules::words("identity.type_countries"));

/// One pattern per (cue kind, language), compiled on first use (init-once cells, no lock): kind -> lang -> cell.
static LANG_RX: LazyLock<HashMap<String, HashMap<String, std::sync::OnceLock<Rx>>>> = LazyLock::new(|| {
    CUES.iter()
        .map(|(kind, by_lang)| {
            (kind.clone(), by_lang.iter().map(|(lang, _)| (lang.clone(), std::sync::OnceLock::new())).collect())
        })
        .collect()
});

fn lang_rx(kind: &str, lang: &str, spec: &RuleSpec) -> &'static Rx {
    let cell = &LANG_RX[kind][lang];
    cell.get_or_init(|| crate::observe::in_family("per-language cues", || Rx::from_spec(spec)))
}

fn type_countries(typ: &str) -> Cow<'static, HashSet<String>> {
    let parts: Vec<&str> = typ.split('_').collect();
    let two = parts[..parts.len().min(2)].join("_");
    if let Some(s) = TYPE_COUNTRIES.get(&two) {
        return Cow::Borrowed(s);
    }
    if let Some(s) = TYPE_COUNTRIES.get(parts[0]) {
        return Cow::Borrowed(s);
    }
    Cow::Owned([parts[0].to_string()].into_iter().collect())
}

fn cue_countries(f: &Text, cue: &Cue) -> Option<HashSet<String>> {
    let txt = f.sub(cue.start, cue.end);
    let Some(by_lang) = CUES.get(&*cue.kind) else {
        let head = cue.kind.split('_').next().unwrap_or("");
        if head.chars().count() == 2 && !registry::TYPES.contains(&*cue.kind) {
            let mut s: HashSet<String> = [head.to_string()].into_iter().collect();
            if txt == "nif" {
                s.insert("PT".into());
            }
            return Some(s);
        }
        return None;
    };
    let tt = Text::new(txt);
    let mut out: HashSet<String> = HashSet::new();
    for (lang, spec) in by_lang {
        if lang_rx(&cue.kind, lang, spec).find_exact(&tt, 0, tt.len()).is_some() {
            {
                let c = LANG_COUNTRIES.get(lang)?;
                out.extend(c.iter().cloned());
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

pub(crate) fn local_type(f: &Text, cue: Option<&Cue>, value: &str, typ: &str, cues: &Cues) -> String {
    let Some(cue) = cue else { return typ.to_string() };
    if NOT_ID_CUE.contains(&*cue.kind) || !registry::TYPES.contains(typ) {
        return typ.to_string();
    }
    let Some(countries) = cue_countries(f, cue) else { return typ.to_string() };
    if !type_countries(typ).is_disjoint(&countries) {
        return typ.to_string();
    }
    let d = digits_only(value);
    let n = d.chars().count();
    for spec in registry::bare(n) {
        if !type_countries(spec.typ).is_disjoint(&countries) && registry::bare_validate(n, spec.typ, &d, cues.today) {
            return spec.typ.to_string();
        }
    }
    cue.kind.to_string()
}
