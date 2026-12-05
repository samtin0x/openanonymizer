//! The rule files (`crates/openanonymizer-core/rules/*.toml`): every pattern of the engine in Rust regex syntax with
//! its lookaround checks (`matching::spec`), and the word lists of the detectors. They are embedded at build time
//! without their comments (`build.rs`) and parsed on first use, one file at a time.
//!
//! A rule is named `file.key`: `views.run` is `[rule.run]` of `views.toml`, `email.file_ext` is `file_ext` under
//! `[words]` of `email.toml`. An `[alternation]` entry lists rules of its file that are tried in order at each
//! position, as the branches of one rule (`alternation`), and a `[lexicon.*]` table a word list (`lexicon`). The
//! cue dispatch tables, the per-language cue patterns, the phone hint languages, the registry layouts, the secret
//! providers and the plate layouts have their own sections (read by their modules through `file()`).

use crate::error::Error;
use crate::matching::{Lexicon, LexiconWords, RuleSpec, Rx};
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, OnceLock};

/// Every rule file: (name, contents).
static SOURCES: &[(&str, &str)] = &[
    ("address", include_str!(concat!(env!("OUT_DIR"), "/address.toml"))),
    ("birth_date", include_str!(concat!(env!("OUT_DIR"), "/birth_date.toml"))),
    ("card", include_str!(concat!(env!("OUT_DIR"), "/card.toml"))),
    ("company", include_str!(concat!(env!("OUT_DIR"), "/company.toml"))),
    ("contact", include_str!(concat!(env!("OUT_DIR"), "/contact.toml"))),
    ("context", include_str!(concat!(env!("OUT_DIR"), "/context.toml"))),
    ("contextual", include_str!(concat!(env!("OUT_DIR"), "/contextual.toml"))),
    ("cue_dispatch", include_str!(concat!(env!("OUT_DIR"), "/cue_dispatch.toml"))),
    ("cue_languages", include_str!(concat!(env!("OUT_DIR"), "/cue_languages.toml"))),
    ("cues", include_str!(concat!(env!("OUT_DIR"), "/cues.toml"))),
    ("device", include_str!(concat!(env!("OUT_DIR"), "/device.toml"))),
    ("document", include_str!(concat!(env!("OUT_DIR"), "/document.toml"))),
    ("email", include_str!(concat!(env!("OUT_DIR"), "/email.toml"))),
    ("expiry", include_str!(concat!(env!("OUT_DIR"), "/expiry.toml"))),
    ("iban", include_str!(concat!(env!("OUT_DIR"), "/iban.toml"))),
    ("judge", include_str!(concat!(env!("OUT_DIR"), "/judge.toml"))),
    ("id_labels", include_str!(concat!(env!("OUT_DIR"), "/id_labels.toml"))),
    ("identity", include_str!(concat!(env!("OUT_DIR"), "/identity.toml"))),
    ("labelled", include_str!(concat!(env!("OUT_DIR"), "/labelled.toml"))),
    ("names", include_str!(concat!(env!("OUT_DIR"), "/names.toml"))),
    // The name tagger's words: the WebAssembly build has no tagger (Fast mode only).
    #[cfg(not(target_arch = "wasm32"))]
    ("ner", include_str!(concat!(env!("OUT_DIR"), "/ner.toml"))),
    ("network", include_str!(concat!(env!("OUT_DIR"), "/network.toml"))),
    ("org", include_str!(concat!(env!("OUT_DIR"), "/org.toml"))),
    ("partial", include_str!(concat!(env!("OUT_DIR"), "/partial.toml"))),
    ("person", include_str!(concat!(env!("OUT_DIR"), "/person.toml"))),
    ("phone", include_str!(concat!(env!("OUT_DIR"), "/phone.toml"))),
    ("quasi", include_str!(concat!(env!("OUT_DIR"), "/quasi.toml"))),
    ("registry", include_str!(concat!(env!("OUT_DIR"), "/registry.toml"))),
    ("schemes", include_str!(concat!(env!("OUT_DIR"), "/schemes.toml"))),
    ("secrets", include_str!(concat!(env!("OUT_DIR"), "/secrets.toml"))),
    ("special", include_str!(concat!(env!("OUT_DIR"), "/special.toml"))),
    ("veto", include_str!(concat!(env!("OUT_DIR"), "/veto.toml"))),
    ("views", include_str!(concat!(env!("OUT_DIR"), "/views.toml"))),
];

/// One parsed rule file.
#[derive(Debug)]
pub(crate) struct RuleFile {
    /// The `[rule.*]` patterns.
    pub(crate) rules: HashMap<String, RuleSpec>,
    /// The whole file.
    pub(crate) table: toml::Table,
}

static PARSED: LazyLock<HashMap<&'static str, (&'static str, OnceLock<RuleFile>)>> =
    LazyLock::new(|| SOURCES.iter().map(|&(name, src)| (name, (src, OnceLock::new()))).collect());

fn parse(name: &str, src: &str) -> RuleFile {
    let table: toml::Table = src.parse().unwrap_or_else(|e| panic!("rules/{name}.toml: {e}"));
    let rules = match table.get("rule") {
        Some(r) => r.clone().try_into().unwrap_or_else(|e| panic!("rules/{name}.toml [rule]: {e}")),
        None => HashMap::new(),
    };
    RuleFile { rules, table }
}

/// The rule file `name` (`views` for `rules/views.toml`).
///
/// # Panics
///
/// If there is no such file or it does not parse (the embedded files are checked by the test suite).
pub(crate) fn file(name: &str) -> &'static RuleFile {
    let (src, cell) = PARSED.get(name).unwrap_or_else(|| panic!("no rule file {name}"));
    cell.get_or_init(|| parse(name, src))
}

fn split(id: &str) -> (&str, &str) {
    id.split_once('.').unwrap_or_else(|| panic!("rule id {id} is not file.key"))
}

/// The pattern `id` (`views.run`).
///
/// # Panics
///
/// If there is no such rule.
#[must_use]
pub(crate) fn spec(id: &str) -> &'static RuleSpec {
    let (f, key) = split(id);
    file(f).rules.get(key).unwrap_or_else(|| panic!("no rule {id}"))
}

/// The pattern `id`, compiled.
///
/// # Panics
///
/// If there is no such rule or it does not compile.
#[must_use]
pub(crate) fn compile(id: &str) -> Rx {
    crate::observe::in_family("module rules", || Rx::try_from_spec(spec(id))).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The rule keys of the alternation `id` (`company.label_f` is `label_f` under `[alternation]` of `company.toml`),
/// or None when there is no such alternation.
///
/// # Panics
/// If a rule file embedded in the crate is malformed, which the rule-file tests rule out.
#[must_use]
pub(crate) fn alternation_branches(id: &str) -> Option<Vec<String>> {
    let (f, key) = split(id);
    let v = file(f).table.get("alternation")?.get(key)?;
    Some(v.clone().try_into().unwrap_or_else(|e| panic!("{id}: {e}")))
}

/// The alternation `id`: one rule whose branches (`any_of`) are the listed rules, tried in order at each position.
///
/// # Panics
///
/// If there is no such alternation, or a branch is not a rule of the same file or does not compile.
#[must_use]
pub(crate) fn alternation(id: &str) -> Rx {
    let (f, _) = split(id);
    let branches = alternation_branches(id).unwrap_or_else(|| panic!("no alternation {id}"));
    let any_of = branches.iter().map(|k| spec(&format!("{f}.{k}")).clone()).collect();
    let spec = RuleSpec { any_of, ..RuleSpec::default() };
    crate::observe::in_family("module rules", || Rx::try_from_spec(&spec)).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The words of the lexicon `id` (`context.example` is `[lexicon.example]` of `context.toml`), or None when there
/// is no such lexicon.
///
/// # Panics
/// If a rule file embedded in the crate is malformed, which the rule-file tests rule out.
#[must_use]
pub(crate) fn lexicon_words(id: &str) -> Option<LexiconWords> {
    let (f, key) = split(id);
    let v = file(f).table.get("lexicon")?.get(key)?;
    Some(v.clone().try_into().unwrap_or_else(|e| panic!("{id}: {e}")))
}

/// The lexicon `id`, compiled.
///
/// # Panics
///
/// If there is no such lexicon or a word does not compile.
#[must_use]
pub(crate) fn lexicon(id: &str) -> Lexicon {
    let words = lexicon_words(id).unwrap_or_else(|| panic!("no lexicon {id}"));
    crate::observe::in_family("module rules", || Lexicon::new(&words))
}

fn word_value(id: &str) -> &'static toml::Value {
    let (f, key) = split(id);
    file(f).table.get("words").and_then(|w| w.get(key)).unwrap_or_else(|| panic!("no word list {id}"))
}

/// The word list or table `id` (`email.file_ext`), as `T`.
///
/// # Panics
///
/// If there is no such entry or it does not have the shape of `T`.
#[must_use]
pub(crate) fn words<T: DeserializeOwned>(id: &str) -> T {
    word_value(id).clone().try_into().unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The word list `id` as a set.
#[must_use]
pub(crate) fn set(id: &str) -> HashSet<String> {
    words(id)
}

/// Every `[rule.*]` pattern of every file, as (`file.key`, rule), sorted.
#[must_use]
pub(crate) fn rule_ids() -> Vec<String> {
    let mut v: Vec<String> =
        SOURCES.iter().flat_map(|(name, _)| file(name).rules.keys().map(move |k| format!("{name}.{k}"))).collect();
    v.sort();
    v
}

/// Every pattern the engine can compile, as (name, rule): the `[rule.*]` patterns, the lexicons, the registry
/// layouts, the cue dispatch patterns, the per-language cue patterns, the phone hint languages, the secret provider
/// rules, the partial-value shapes and dispatch tables and the plate layouts.
///
/// # Panics
/// If a rule file embedded in the crate is malformed, which the rule-file tests rule out.
#[must_use]
pub fn all_specs() -> Vec<(String, RuleSpec)> {
    let mut out: Vec<(String, RuleSpec)> = rule_ids().into_iter().map(|id| (id.clone(), spec(&id).clone())).collect();
    let nested =
        |v: &toml::Value, what: &str| -> RuleSpec { v.clone().try_into().unwrap_or_else(|e| panic!("{what}: {e}")) };
    for (name, _) in SOURCES {
        let Some(lexicons) = file(name).table.get("lexicon").and_then(toml::Value::as_table) else { continue };
        for (key, words) in lexicons {
            let words: LexiconWords = words.clone().try_into().unwrap_or_else(|e| panic!("{name}.{key}: {e}"));
            for (k, s) in Lexicon::specs(&words).into_iter().enumerate() {
                out.push((format!("lexicon:{name}.{key}[{k}]"), s));
            }
        }
    }
    for row in file("registry").table["layout"].as_array().into_iter().flatten() {
        let name = format!("registry.layout[{}]", row["type"].as_str().unwrap_or_default());
        out.push((name.clone(), nested(&row["rule"], &name)));
    }
    let dispatch = [("cue_dispatch", None), ("partial", Some("context")), ("partial", Some("phrases"))];
    for (f, only) in dispatch {
        for (table, scripts) in &file(f).table {
            if only.is_some_and(|t| t != table) {
                continue;
            }
            for (script, d) in scripts.as_table().into_iter().flatten() {
                for (c, r) in d.get("rule").and_then(toml::Value::as_table).into_iter().flatten() {
                    let name = format!("{f}.{table}.{script}[{c}]");
                    out.push((name.clone(), nested(r, &name)));
                }
            }
        }
    }
    for row in file("partial").table["shape"].as_array().into_iter().flatten() {
        let name = format!("partial.shape[{}]", row["name"].as_str().unwrap_or_default());
        out.push((name.clone(), nested(&row["rule"], &name)));
    }
    for (kind, langs) in &file("cue_languages").table {
        for (lang, r) in langs.as_table().into_iter().flatten() {
            let name = format!("cue_languages.{kind}.{lang}");
            out.push((name.clone(), nested(r, &name)));
        }
    }
    for (lang, r) in file("phone").table["hint_language"].as_table().into_iter().flatten() {
        let name = format!("phone.hint_language.{lang}");
        out.push((name.clone(), nested(r, &name)));
    }
    for row in file("secrets").table["provider"].as_array().into_iter().flatten() {
        let n = row["name"].as_str().unwrap_or_default();
        out.push((format!("secrets.provider[{n}]"), nested(&row["rule"], n)));
        if let Some(kw) = row.get("keyword") {
            out.push((format!("secrets.provider[{n}].keyword"), nested(kw, n)));
        }
    }
    for row in file("document").table["plate"].as_array().into_iter().flatten() {
        let name = format!("document.plate[{}]", row["country"].as_str().unwrap_or_default());
        out.push((name.clone(), nested(&row["rule"], &name)));
    }
    out
}

/// Compile every pattern of [`all_specs`] with all its variants (each in a fresh `Rx`; the engine's lazily compiled
/// caches are not touched). Returns one error per failing pattern.
#[must_use]
pub fn check_patterns() -> Vec<Error> {
    all_specs()
        .into_iter()
        .filter_map(|(name, s)| {
            Rx::try_from_spec(&s).and_then(|r| r.validate()).err().map(|e| match e {
                Error::Pattern { message, .. } => Error::Pattern { name, message },
                other => other,
            })
        })
        .collect()
}

/// A rule of the rule files, compiled on first use.
macro_rules! rule {
    ($id:expr) => {
        std::sync::LazyLock::new(|| $crate::rules::compile($id))
    };
}

/// A plain Rust regex written in the code, compiled on first use.
macro_rules! rx {
    ($p:expr) => {
        std::sync::LazyLock::new(|| $crate::observe::in_family("inline", || $crate::matching::Rx::new($p)))
    };
    ($p:expr, followed_by $f:expr) => {
        std::sync::LazyLock::new(|| {
            $crate::observe::in_family("inline", || {
                $crate::matching::Rx::from_spec(&$crate::matching::RuleSpec::regex($p).followed_by($f))
            })
        })
    };
}
pub(crate) use {rule, rx};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every rule file parses and every pattern compiles, with every variant compiled on first use.
    #[test]
    fn every_rule_compiles() {
        let errors = check_patterns();
        assert!(errors.is_empty(), "{errors:?}");
    }
}
