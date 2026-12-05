//! The run manifest: a values-free record of how texts were de-identified, for the documentation of a release.
use super::mapping::family_kind;
use super::{LimitPolicy, Redaction, Redactor};
use crate::error::Error;
use crate::surrogate::{policy, Replace, SURROGATE_VERSION};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// A values-free record of a run: the engine version, the options (mode, replacement, surrogate profile and
/// policy), the key's fingerprint (never the key), and per type how many matches were replaced and what their
/// replacements keep of the originals.
///
/// ```
/// use openanonymizer_core::{Manifest, Redactor};
///
/// let r = Redactor::new();
/// let mut manifest = Manifest::new(&r);
/// manifest.add(&r.redact("Write to ana.example@example.org")?);
/// let json = manifest.to_json();
/// assert!(json.contains(r#""EMAIL":{"action":"placeholder","count":1"#));
/// assert!(!json.contains("ana.example"));
/// # Ok::<(), openanonymizer_core::Error>(())
/// ```
#[derive(Clone, Debug)]
pub struct Manifest {
    options: Value,
    replace: Replace,
    /// What a type without a surrogate rule gets: `placeholder` or `keyed placeholder`.
    default_action: &'static str,
    policy: BTreeMap<&'static str, Value>,
    texts: u64,
    incomplete: u64,
    /// type -> (matches, of them replaced by a placeholder)
    types: BTreeMap<String, (u64, u64)>,
}

/// The version of the manifest's format.
const MANIFEST_VERSION: u32 = 1;

fn limit_name(p: LimitPolicy) -> &'static str {
    match p {
        LimitPolicy::Mask => "mask",
        LimitPolicy::Refuse => "refuse",
        LimitPolicy::Report => "report",
    }
}

/// The name tagger setting that applies: `"off"` in Fast mode, which never runs the tagger, and in the
/// WebAssembly build, which has none.
fn names_model(r: &Redactor) -> &'static str {
    #[cfg(not(target_arch = "wasm32"))]
    if r.mode().judges() {
        return r.names_model().as_str();
    }
    #[cfg(target_arch = "wasm32")]
    let _ = r;
    "off"
}

/// Whether `replacement` is a placeholder of type `kind` (`<KIND_...>`).
fn is_placeholder(kind: &str, replacement: &str) -> bool {
    replacement
        .strip_prefix('<')
        .and_then(|r| r.strip_prefix(kind))
        .is_some_and(|r| r.starts_with('_') && r.ends_with('>'))
}

impl Manifest {
    /// An empty manifest of the options of `r`.
    #[must_use]
    pub fn new(r: &Redactor) -> Manifest {
        let surrogate = r.replace() == Replace::Surrogate;
        let (source, id) = match (r.key(), r.replace()) {
            (Some(key), Replace::Keyed | Replace::Surrogate) => ("caller", Value::String(key.id())),
            (None, Replace::Surrogate) => ("random per mapping", Value::Null),
            _ => ("none", Value::Null),
        };
        let mut key = json!({"source": source, "id": id});
        if source == "caller" {
            key["scope"] = json!(if r.key_scoped() { "release" } else { "cross-release" });
        }
        let mut options = json!({
            "mode": r.mode().as_str(),
            "names_model": names_model(r),
            "strict_rules": r.strict(),
            "categories": {"names": r.names(), "orgs": true, "quasi": r.quasi(), "special": r.special()},
            "on_limit": limit_name(r.on_limit()),
            "replace": r.replace().as_str(),
            "key": key,
        });
        let mut rules = BTreeMap::new();
        if surrogate {
            options["surrogate_profile"] = json!(r.surrogate_profile().as_str());
            options["surrogate_version"] = json!(SURROGATE_VERSION);
            for row in policy(r.surrogate_profile()) {
                rules.insert(row.kind, json!({"action": row.action, "kept": row.kept, "validity": row.validity}));
            }
        }
        let default_action = if source == "caller" { "keyed placeholder" } else { "placeholder" };
        Manifest {
            options,
            replace: r.replace(),
            default_action,
            policy: rules,
            texts: 0,
            incomplete: 0,
            types: BTreeMap::new(),
        }
    }

    /// Count one match. In surrogate mode the piece of a split value (`<TYPE>_CONT`) counts under its type, which
    /// gave both pieces one replacement.
    fn count(&mut self, kind: &str, replacement: &str) {
        let kind = if self.replace == Replace::Surrogate { family_kind(kind) } else { kind };
        let c = self.types.entry(kind.to_owned()).or_default();
        c.0 += 1;
        if is_placeholder(kind, replacement) {
            c.1 += 1;
        }
    }

    /// Count the matches of one redacted text.
    pub fn add(&mut self, redaction: &Redaction) {
        self.texts += 1;
        self.incomplete += u64::from(!redaction.complete);
        for (m, r) in redaction.matches.iter().zip(&redaction.replacements) {
            self.count(&m.kind, r);
        }
    }

    /// Count the matches of a JSON result of any binding: of `redact_text_json`, of `redact_release_json` or of
    /// `redact_messages_json`.
    ///
    /// # Errors
    /// [`Error::Request`] when `result` is not one of those results.
    pub fn add_json(&mut self, result: &str) -> Result<(), Error> {
        let bad = |message: &str| Error::Request { message: format!("manifest: {message}") };
        let v: Value = serde_json::from_str(result).map_err(|e| bad(&e.to_string()))?;
        let complete = v.get("complete").and_then(Value::as_bool).ok_or_else(|| bad("a result has no \"complete\""))?;
        let texts = v.get("texts").and_then(Value::as_u64).unwrap_or(1);
        let table = v.get("placeholders").or_else(|| v.get("replacements")).and_then(Value::as_object);
        let items = ["matches", "replacements", "findings"].iter().find_map(|k| v.get(*k).and_then(Value::as_array));
        let items = items.ok_or_else(|| bad("a result has no matches, replacements or findings"))?;
        for item in items {
            let replacement = item.get("placeholder").or_else(|| item.get("replacement")).and_then(Value::as_str);
            let replacement = replacement.ok_or_else(|| bad("a match has no placeholder or replacement"))?;
            let kind = item
                .get("type")
                .or_else(|| table.and_then(|t| t.get(replacement)).and_then(|e| e.get("type")))
                .and_then(Value::as_str)
                .ok_or_else(|| bad("a match has no type"))?
                .to_owned();
            self.count(&kind, replacement);
        }
        self.texts += texts;
        self.incomplete += u64::from(!complete);
        Ok(())
    }

    /// The manifest as JSON, the same in every binding.
    #[must_use]
    pub fn to_json(&self) -> String {
        let default_action = self.default_action;
        let types: Map<String, Value> = self
            .types
            .iter()
            .map(|(kind, &(count, placeholders))| {
                let mut t = match self.policy.get(kind.as_str()) {
                    Some(rule) => rule.clone(),
                    None => json!({"action": default_action}),
                };
                t["count"] = json!(count);
                if self.replace == Replace::Surrogate && rule_action(&t) != default_action {
                    t["placeholders"] = json!(placeholders);
                }
                (kind.clone(), t)
            })
            .collect();
        let mut out = json!({
            "manifest_version": MANIFEST_VERSION,
            "engine": {"name": "openanonymizer", "version": env!("CARGO_PKG_VERSION")},
            "options": self.options,
            "texts": self.texts,
            "incomplete_texts": self.incomplete,
            "types": types,
        });
        if self.replace == Replace::Surrogate {
            out["policy"] = json!({"default": default_action, "rules": self.policy});
        }
        out.to_string()
    }
}

fn rule_action(t: &Value) -> &str {
    t.get("action").and_then(Value::as_str).unwrap_or("")
}

impl Redactor {
    /// The run manifest of `results`, JSON results of this redactor's `redact_text_json`, `redact_release_json` or
    /// `redact_messages_json` ([`Manifest`]).
    ///
    /// # Errors
    /// [`Error::Request`] when a result is not one of those.
    pub fn manifest_json<S: AsRef<str>>(&self, results: &[S]) -> Result<String, Error> {
        let mut m = Manifest::new(self);
        for r in results {
            m.add_json(r.as_ref())?;
        }
        Ok(m.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_told_from_surrogates() {
        assert!(is_placeholder("EMAIL", "<EMAIL_1>"));
        assert!(is_placeholder("EMAIL", "<EMAIL_3f9a0c41d2e7>"));
        assert!(!is_placeholder("EMAIL", "ofu@kelamu.example"));
        assert!(!is_placeholder("EMAIL", "<EMAIL"));
    }
}
