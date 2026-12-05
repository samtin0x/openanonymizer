//! The provider rules (`[[provider]]` of `rules/secrets.toml`) and the literal needles that gate them.

use crate::matching::{RuleSpec, Rx};
use crate::rules;
use std::sync::LazyLock;

/// How a provider rule's match is judged (its `mode`).
#[derive(Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    /// The format alone is specific enough.
    Format,
    /// An embedded checksum decides; failing it, a label or keyword makes it `SECRET_UNVERIFIED`.
    Checksum,
    /// A weak shape, reported only next to a secret label or the provider's keyword.
    Labelled,
}

/// The embedded checksum of a `Mode::Checksum` rule (its `check`).
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Check {
    /// GitHub / npm tokens: CRC32 of the body, base62.
    GithubCrc32,
    /// GitLab routable tokens: CRC32 of the payload, base36.
    GitlabRoutable,
    Discord,
}

/// Rules with special handling in `find`, worked out once when RULES loads.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum RuleKind {
    Jwt,
    GcpApiKey,
    Other,
}

pub(crate) struct Rule {
    pub(crate) needles: Vec<String>,
    pub(crate) rx: Rx,
    pub(crate) has_v: bool,
    pub(crate) mode: Mode,
    pub(crate) kw: Option<Rx>,
    pub(crate) chk: Option<Check>,
    /// the placeholder check looks at the body after the `prefix_`
    pub(crate) body_after_prefix: bool,
    /// a repeated character run is normal in this format (the placeholder check tolerates it)
    pub(crate) repeats_ok: bool,
    pub(crate) kind: RuleKind,
}

/// One `[[provider]]` entry of the rule file.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Provider {
    name: String,
    needles: Vec<String>,
    mode: Mode,
    check: Option<Check>,
    rule: RuleSpec,
    keyword: Option<RuleSpec>,
}

pub(crate) static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let providers: Vec<Provider> = rules::file("secrets").table["provider"]
        .clone()
        .try_into()
        .unwrap_or_else(|e| panic!("secrets.toml [[provider]]: {e}"));
    providers
        .into_iter()
        .map(|p| {
            let name = p.name.as_str();
            let rx = crate::observe::in_family("secret rules", || Rx::from_spec(&p.rule));
            Rule {
                body_after_prefix: matches!(name, "github_token" | "npm_token"),
                repeats_ok: matches!(
                    name,
                    "twitter_bearer"
                        | "fcm_server_key"
                        | "jwt"
                        | "pypi_token"
                        | "onepassword_sa"
                        | "intercom_token"
                        | "grafana_key"
                ),
                kind: match name {
                    "jwt" => RuleKind::Jwt,
                    "gcp_api_key" => RuleKind::GcpApiKey,
                    _ => RuleKind::Other,
                },
                needles: p.needles.into_iter().filter(|s| !s.is_empty()).collect(),
                has_v: rx.group_index("v").is_some(),
                rx,
                mode: p.mode,
                kw: p.keyword.as_ref().map(|k| crate::observe::in_family("secret rules", || Rx::from_spec(k))),
                chk: p.check,
            }
        })
        .collect()
});

/// Every provider rule's needles in one automaton: which needles occur in a text is one overlapping scan instead of
/// a substring search per needle per rule (`s.contains(nd)` for ~140 rules).
pub(crate) struct Needles {
    /// all distinct needles; None if the automaton cannot be built (then each rule searches its own needles)
    pub(crate) ac: Option<aho_corasick::AhoCorasick>,
    /// number of distinct needles
    pub(crate) count: usize,
    /// per rule (index into RULES), the ids of its needles
    pub(crate) by_rule: Vec<Vec<usize>>,
}

pub(crate) static NEEDLES: LazyLock<Needles> = LazyLock::new(|| {
    let mut uniq: Vec<String> = vec![];
    let mut ids: Vec<Vec<usize>> = vec![];
    for r in RULES.iter() {
        let mut v = vec![];
        for nd in &r.needles {
            let k = uniq.iter().position(|u| u == nd).unwrap_or_else(|| {
                uniq.push(nd.clone());
                uniq.len() - 1
            });
            v.push(k);
        }
        ids.push(v);
    }
    let ac = aho_corasick::AhoCorasick::builder()
        .match_kind(aho_corasick::MatchKind::Standard)
        .kind(Some(aho_corasick::AhoCorasickKind::DFA))
        .build(&uniq)
        .ok();
    // as for the cue-dispatch gate: the exact fallback is slower, so a build failure must not go unnoticed
    debug_assert!(ac.is_some(), "the provider-rule needle automaton does not build");
    Needles { ac, count: uniq.len(), by_rule: ids }
});

#[cfg(test)]
mod tests {
    use super::*;

    /// The provider-rule needles build one automaton (without it, each rule searches its own needles: exact but
    /// slower).
    #[test]
    fn needles_build_one_automaton() {
        assert!(NEEDLES.ac.is_some());
    }
}
