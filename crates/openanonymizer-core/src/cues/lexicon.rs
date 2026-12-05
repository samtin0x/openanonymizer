//! The per-language cue data: every cue kind's patterns by language, and the value shape per kind.

use crate::matching::RuleSpec;
use crate::rules;
use std::collections::HashMap;
use std::sync::LazyLock;

pub static SHAPE: LazyLock<HashMap<String, (usize, usize)>> = LazyLock::new(|| rules::words("cues.shape"));

/// The patterns of one cue kind, one per language: (language, pattern).
type LangPatterns = Vec<(String, RuleSpec)>;

/// Per cue kind, the cue words of each language (`rules/cue_languages.toml`).
pub static CUES: LazyLock<HashMap<String, LangPatterns>> = LazyLock::new(|| {
    rules::file("cue_languages")
        .table
        .iter()
        .map(|(kind, langs)| {
            let langs: HashMap<String, RuleSpec> =
                langs.clone().try_into().unwrap_or_else(|e| panic!("cue_languages.{kind}: {e}"));
            (kind.clone(), langs.into_iter().collect())
        })
        .collect()
});
