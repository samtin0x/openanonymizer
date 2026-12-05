//! The `openanonymizer` block of a model directory's `config.json`: which outputs the network has, and how its
//! tagger runs.
//!
//! - **Schema 1:** no `config.json`, no block in it, or `"schema": 1`. The network is the judge alone: its judge
//!   output is `judge_logits` when the session has one, else its first output.
//! - **Schema 2:** the network also has a tagger, a token output of four independent three-way heads (`GIVEN`,
//!   `FAMILY`, `ORG`, `LOC` × `O`, `B`, `I`), described by the `tagger` block.
//!
//! ```json
//! "openanonymizer": {
//!   "schema": 2,
//!   "judge":  { "output": "judge_logits", "labels": ["not_personal", "personal"], "max_tokens": 128 },
//!   "tagger": {
//!     "output": "token_logits",
//!     "heads": ["GIVEN", "FAMILY", "ORG", "LOC"], "tags": ["O", "B", "I"], "emit": ["GIVEN", "FAMILY", "ORG"],
//!     "window_tokens": 256, "stride_tokens": 192, "max_windows": 64, "batch_windows": 8,
//!     "thresholds": { "balanced": { "person": 0.85, "org": 0.85 }, "strict": { "person": 0.85, "org": 0.85 } }
//!   }
//! }
//! ```
//!
//! The keys are the modes' former names, kept so that the published model's `config.json` need not change: the
//! engine's Full mode reads `thresholds.strict` (Full mode was called Strict when the model was published);
//! `thresholds.balanced` is the key of an earlier mode, still parsed so that the configurations written for it
//! load, and unused by the engine.
//!
//! A schema above 2 needs a newer engine. Unknown keys and heads are ignored; everything else that is malformed
//! fails the load.
use crate::{ModelError, MAX_TOKENS};
use serde_json::Value;
use std::path::Path;

/// The configuration file of a model directory (optional for a schema 1 model).
pub const CONFIG_FILE: &str = "config.json";
/// The key of the engine's block in [`CONFIG_FILE`].
pub const BLOCK: &str = "openanonymizer";
/// The highest schema this engine reads.
pub const MAX_SCHEMA: u64 = 2;
/// The judge output of a schema 2 network, and the one a schema 1 network is read from when it has it.
pub const JUDGE_OUTPUT: &str = "judge_logits";
/// The tags of every tagger head, in the order of its three logits.
pub const TAGS: [&str; 3] = ["O", "B", "I"];
/// The judge's labels, in the order of its two logits.
pub const JUDGE_LABELS: [&str; 2] = ["not_personal", "personal"];
/// The heads a tagger must have: the two parts of a person's name.
pub const REQUIRED_HEADS: [&str; 2] = ["GIVEN", "FAMILY"];

/// The longest window the network reads, in tokens (XLM-R has 514 positions, two of them reserved).
const MAX_WINDOW_TOKENS: usize = 512;

/// What a model directory's configuration says about its network.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ModelConfig {
    /// 1: the judge alone; 2: the judge and, with [`ModelConfig::tagger`], a tagger.
    pub schema: u64,
    /// The name of the judge output; None: [`JUDGE_OUTPUT`] when the session has it, else the first output.
    pub judge_output: Option<String>,
    /// The tagger of a schema 2 network.
    pub tagger: Option<TaggerConfig>,
}

impl Default for ModelConfig {
    /// Schema 1: the judge alone.
    fn default() -> ModelConfig {
        ModelConfig { schema: 1, judge_output: None, tagger: None }
    }
}

/// How the tagger of a schema 2 network runs.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TaggerConfig {
    /// The name of the token output: `[batch, tokens, 3 × heads]` logits.
    pub output: String,
    /// The heads, in the order of the token output: head `h` has the logits `3h..3h + 3` ([`TAGS`]).
    pub heads: Vec<String>,
    /// The heads whose entities the engine may report (default `GIVEN`, `FAMILY`, `ORG`).
    pub emit: Vec<String>,
    /// The tokens of a window, `<s>` and `</s>` included (default 256).
    pub window_tokens: usize,
    /// The tokens between the starts of two windows (default 192).
    pub stride_tokens: usize,
    /// The most windows of a text (default 64); a longer text is tagged in part and flagged incomplete.
    pub max_windows: usize,
    /// The windows of one batch (default 8).
    pub batch_windows: usize,
    /// The span thresholds this checkpoint was calibrated for.
    pub thresholds: Thresholds,
}

impl TaggerConfig {
    /// The width of the token output's last axis: three logits per head.
    #[must_use]
    pub fn width(&self) -> usize {
        3 * self.heads.len()
    }

    /// The tokens of a window without its `<s>` and `</s>`.
    #[must_use]
    pub fn window_body(&self) -> usize {
        self.window_tokens - 2
    }
}

/// The calibrated span thresholds of a tagger, per mode; a missing value leaves the engine's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Thresholds {
    /// `balanced`: the key of the former Balanced mode, parsed and unused by the engine.
    pub balanced: KindThresholds,
    /// `strict`: Full mode (the key keeps the mode's former name, as in the published `config.json`).
    pub strict: KindThresholds,
}

/// The thresholds of one mode: the least score a PERSON or ORGANIZATION span needs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct KindThresholds {
    /// A PERSON span (scored by its best part).
    pub person: Option<f64>,
    /// An ORGANIZATION span.
    pub org: Option<f64>,
}

impl ModelConfig {
    /// The configuration of the model directory `dir`: schema 1 without a [`CONFIG_FILE`].
    ///
    /// # Errors
    /// [`ModelError::Load`] when the file cannot be read or is not JSON, or its block is malformed.
    pub fn read(dir: &Path) -> Result<ModelConfig, ModelError> {
        let path = dir.join(CONFIG_FILE);
        if !path.exists() {
            return Ok(ModelConfig::default());
        }
        let load = |message: String| ModelError::Load { message: format!("{}: {message}", path.display()) };
        let raw = std::fs::read_to_string(&path).map_err(|e| load(e.to_string()))?;
        let json: Value = serde_json::from_str(&raw).map_err(|e| load(e.to_string()))?;
        ModelConfig::from_json(&json).map_err(load)
    }

    /// The configuration in a parsed `config.json`.
    ///
    /// # Errors
    /// What is wrong with the block.
    pub fn from_json(json: &Value) -> Result<ModelConfig, String> {
        let Some(block) = json.get(BLOCK) else { return Ok(ModelConfig::default()) };
        let block = object(block, BLOCK)?;
        let schema = block.get("schema").and_then(Value::as_u64).ok_or("\"schema\" is not a positive integer")?;
        if schema > MAX_SCHEMA {
            return Err(format!("schema {schema} needs a newer engine (this one reads schema {MAX_SCHEMA} at most)"));
        }
        if schema == 0 {
            return Err("schema 0 does not exist".to_owned());
        }
        let judge_output = match block.get("judge") {
            Some(judge) => judge_block(judge)?,
            None => None,
        };
        let tagger = match block.get("tagger") {
            Some(tagger) if schema >= 2 => Some(tagger_block(tagger)?),
            _ => None,
        };
        Ok(ModelConfig { schema, judge_output, tagger })
    }
}

fn object<'a>(v: &'a Value, name: &str) -> Result<&'a serde_json::Map<String, Value>, String> {
    v.as_object().ok_or_else(|| format!("\"{name}\" is not an object"))
}

fn strings(v: &Value, name: &str) -> Result<Vec<String>, String> {
    v.as_array()
        .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>())
        .ok_or_else(|| format!("\"{name}\" is not a list of strings"))
}

/// The judge output named by the `judge` block, after checking its labels and input length.
fn judge_block(v: &Value) -> Result<Option<String>, String> {
    let judge = object(v, "judge")?;
    if let Some(labels) = judge.get("labels") {
        if strings(labels, "judge.labels")? != JUDGE_LABELS {
            return Err(format!("\"judge.labels\" must be {JUDGE_LABELS:?}"));
        }
    }
    if let Some(max) = judge.get("max_tokens") {
        if max.as_u64() != Some(MAX_TOKENS as u64) {
            return Err(format!("\"judge.max_tokens\" must be {MAX_TOKENS}, the judge input length of this engine"));
        }
    }
    match judge.get("output") {
        Some(name) => Ok(Some(name.as_str().ok_or("\"judge.output\" is not a string")?.to_owned())),
        None => Ok(None),
    }
}

fn tagger_block(v: &Value) -> Result<TaggerConfig, String> {
    let t = object(v, "tagger")?;
    let output = t.get("output").and_then(Value::as_str).ok_or("\"tagger.output\" is not a string")?.to_owned();
    let heads = strings(t.get("heads").ok_or("\"tagger.heads\" is missing")?, "tagger.heads")?;
    for required in REQUIRED_HEADS {
        if !heads.iter().any(|h| h == required) {
            return Err(format!("\"tagger.heads\" has no {required} head"));
        }
    }
    if (1..heads.len()).any(|i| heads[..i].contains(&heads[i])) {
        return Err("\"tagger.heads\" names a head twice".to_owned());
    }
    let tags = strings(t.get("tags").ok_or("\"tagger.tags\" is missing")?, "tagger.tags")?;
    if tags != TAGS {
        return Err(format!("\"tagger.tags\" must be {TAGS:?}"));
    }
    let emit = match t.get("emit") {
        Some(e) => strings(e, "tagger.emit")?,
        None => ["GIVEN", "FAMILY", "ORG"]
            .iter()
            .filter(|h| heads.iter().any(|x| x == *h))
            .map(|h| (*h).to_owned())
            .collect(),
    };
    let count = |key: &str, default: usize| -> Result<usize, String> {
        match t.get(key) {
            None => Ok(default),
            Some(v) => v
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|&n| n > 0)
                .ok_or_else(|| format!("\"tagger.{key}\" is not a positive integer")),
        }
    };
    let window_tokens = count("window_tokens", 256)?;
    if !(3..=MAX_WINDOW_TOKENS).contains(&window_tokens) {
        return Err(format!("\"tagger.window_tokens\" must be from 3 to {MAX_WINDOW_TOKENS}"));
    }
    let stride_tokens = count("stride_tokens", 192)?;
    if stride_tokens > window_tokens - 2 {
        return Err("\"tagger.stride_tokens\" leaves tokens between two windows untagged".to_owned());
    }
    let thresholds = match t.get("thresholds") {
        Some(v) => thresholds(v)?,
        None => Thresholds::default(),
    };
    Ok(TaggerConfig {
        output,
        heads,
        emit,
        window_tokens,
        stride_tokens,
        max_windows: count("max_windows", 64)?,
        batch_windows: count("batch_windows", 8)?,
        thresholds,
    })
}

fn thresholds(v: &Value) -> Result<Thresholds, String> {
    let t = object(v, "tagger.thresholds")?;
    let mode = |name: &str| -> Result<KindThresholds, String> {
        let Some(m) = t.get(name) else { return Ok(KindThresholds::default()) };
        let m = object(m, name)?;
        let value = |kind: &str| -> Result<Option<f64>, String> {
            match m.get(kind) {
                None => Ok(None),
                Some(x) => x
                    .as_f64()
                    .filter(|p| (0.0..=1.0).contains(p))
                    .map(Some)
                    .ok_or_else(|| format!("\"tagger.thresholds.{name}.{kind}\" is not a probability")),
            }
        };
        Ok(KindThresholds { person: value("person")?, org: value("org")? })
    };
    Ok(Thresholds { balanced: mode("balanced")?, strict: mode("strict")? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn contract() -> Value {
        json!({
            "architectures": ["XLMRobertaForSequenceClassification"],
            "openanonymizer": {
                "schema": 2,
                "judge":  { "output": "judge_logits", "labels": ["not_personal", "personal"], "max_tokens": 128 },
                "tagger": {
                    "output": "token_logits",
                    "heads": ["GIVEN", "FAMILY", "ORG", "LOC"],
                    "tags": ["O", "B", "I"],
                    "emit": ["GIVEN", "FAMILY", "ORG"],
                    "window_tokens": 256, "stride_tokens": 192, "max_windows": 64, "batch_windows": 8,
                    "thresholds": {
                        "balanced": { "person": 0.80, "org": 0.85 },
                        "strict":   { "person": 0.55, "org": 0.65 }
                    }
                }
            }
        })
    }

    fn with(mut v: Value, path: &[&str], value: Value) -> Value {
        let mut at = &mut v["openanonymizer"];
        for key in &path[..path.len() - 1] {
            at = &mut at[*key];
        }
        at[path[path.len() - 1]] = value;
        v
    }

    fn error(v: &Value) -> String {
        ModelConfig::from_json(v).expect_err("a malformed block fails")
    }

    #[test]
    fn the_contract_block_is_read() {
        let c = ModelConfig::from_json(&contract()).unwrap();
        assert_eq!(c.schema, 2);
        assert_eq!(c.judge_output.as_deref(), Some("judge_logits"));
        let t = c.tagger.unwrap();
        assert_eq!(t.output, "token_logits");
        assert_eq!(t.heads, ["GIVEN", "FAMILY", "ORG", "LOC"]);
        assert_eq!(t.emit, ["GIVEN", "FAMILY", "ORG"]);
        assert_eq!((t.window_tokens, t.stride_tokens, t.max_windows, t.batch_windows), (256, 192, 64, 8));
        assert_eq!((t.width(), t.window_body()), (12, 254));
        assert_eq!(t.thresholds.balanced, KindThresholds { person: Some(0.80), org: Some(0.85) });
        assert_eq!(t.thresholds.strict, KindThresholds { person: Some(0.55), org: Some(0.65) });
    }

    #[test]
    fn a_config_without_the_block_is_schema_1() {
        let hf = json!({"architectures": ["XLMRobertaForSequenceClassification"], "num_labels": 2});
        assert_eq!(ModelConfig::from_json(&hf).unwrap(), ModelConfig::default());
        let one = json!({"openanonymizer": {"schema": 1}});
        assert_eq!(ModelConfig::from_json(&one).unwrap(), ModelConfig::default());
        let dir = std::env::temp_dir().join(format!("openanonymizer-config-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(ModelConfig::read(&dir).unwrap(), ModelConfig::default(), "no file");
        std::fs::write(dir.join(CONFIG_FILE), "{not json").unwrap();
        assert!(matches!(ModelConfig::read(&dir), Err(ModelError::Load { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn defaults_fill_the_missing_tagger_keys() {
        let mut v = contract();
        let t = v["openanonymizer"]["tagger"].as_object_mut().unwrap();
        for key in ["emit", "window_tokens", "stride_tokens", "max_windows", "batch_windows", "thresholds"] {
            t.remove(key);
        }
        let t = ModelConfig::from_json(&v).unwrap().tagger.unwrap();
        assert_eq!(t.emit, ["GIVEN", "FAMILY", "ORG"]);
        assert_eq!((t.window_tokens, t.stride_tokens, t.max_windows, t.batch_windows), (256, 192, 64, 8));
        assert_eq!(t.thresholds, Thresholds::default());
    }

    #[test]
    fn unknown_keys_and_heads_are_ignored() {
        let v = with(contract(), &["tagger", "heads"], json!(["GIVEN", "FAMILY", "ORG", "LOC", "TITLE"]));
        let v = with(v, &["tagger", "future"], json!({"x": 1}));
        let t = ModelConfig::from_json(&v).unwrap().tagger.unwrap();
        assert_eq!(t.width(), 15);
    }

    #[test]
    fn a_tagger_block_of_schema_1_is_ignored() {
        let v = with(contract(), &["schema"], json!(1));
        assert_eq!(ModelConfig::from_json(&v).unwrap().tagger, None);
    }

    #[test]
    fn malformed_blocks_fail() {
        assert!(error(&with(contract(), &["schema"], json!(3))).contains("needs a newer engine"));
        assert!(error(&with(contract(), &["schema"], json!(0))).contains("schema 0"));
        assert!(error(&with(contract(), &["schema"], json!("2"))).contains("schema"));
        assert!(error(&with(contract(), &["tagger", "tags"], json!(["B", "I", "O"]))).contains("tags"));
        assert!(error(&with(contract(), &["tagger", "heads"], json!(["GIVEN", "ORG"]))).contains("FAMILY"));
        assert!(error(&with(contract(), &["tagger", "heads"], json!(["GIVEN", "FAMILY", "GIVEN"]))).contains("twice"));
        assert!(error(&with(contract(), &["tagger", "output"], json!(7))).contains("output"));
        assert!(error(&with(contract(), &["tagger", "window_tokens"], json!(600))).contains("window_tokens"));
        assert!(error(&with(contract(), &["tagger", "stride_tokens"], json!(255))).contains("untagged"));
        assert!(error(&with(contract(), &["tagger", "batch_windows"], json!(0))).contains("batch_windows"));
        assert!(error(&with(contract(), &["tagger", "thresholds", "strict", "org"], json!(1.5))).contains("org"));
        assert!(error(&with(contract(), &["judge", "labels"], json!(["personal", "not_personal"]))).contains("labels"));
        assert!(error(&with(contract(), &["judge", "max_tokens"], json!(256))).contains("max_tokens"));
        assert!(error(&json!({"openanonymizer": []})).contains("not an object"));
    }
}
