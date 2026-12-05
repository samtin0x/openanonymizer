//! `ner-dump` and `ner-parity`: the name tagger of a judge model on texts, and its parity with a reference decoder's
//! output file.
//!
//! The reference has one JSON line per text: `id`, `text`, `ids` and `offsets` of the whole encoding (code points
//! of the text with its digits in ASCII), `kept` (the body tokens the decoder reads), `probs` (per body token and
//! head, the probabilities of `O`, `B` and `I`), `incomplete`, and `entities`: `scored` (every person, organisation
//! and place before the thresholds) and the spans each threshold set of the model's `config.json` emits,
//! `balanced`, `balanced_org`, `strict` and `strict_org`, as `[start, end, type, score, parts]`. The engine's
//! Full mode uses the `strict` set (its former name, the key of its thresholds in the model's `config.json`);
//! `balanced` is the set of an earlier mode, still in the reference.
//!
//! `ner-parity` tags every text of the reference and checks, per text: the same decoder tokens (id and offsets),
//! every probability within [`PROBABILITY_TOLERANCE`], the same completeness, and in each configuration the same
//! emitted spans, except those scored within [`THRESHOLD_TOLERANCE`] of their threshold (`near_threshold`).
//! Differences in the scored entities before the thresholds are reported, not failed: only what a configuration
//! emits is the contract.
//! Both sides must batch alike (the contract's windows, in batches of 8): the int8 network's scores depend on it.
//!
//! `ner-dump` writes the engine's side for a corpus in the same layout, with `tokens` (`[id, start, end]` of the
//! decoder tokens) and their `probs` in place of the whole encoding.
use crate::corpus;
use openanonymizer_core::judge::ner::{decode, Entity, NerThresholds, Tagged, Tagger};
use openanonymizer_core::text::views::ascii_digits;
use openanonymizer_model::config::KindThresholds;
use openanonymizer_model::{Classifier, Options};
use rayon::prelude::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The largest difference of a probability between the engine and the reference.
pub(crate) const PROBABILITY_TOLERANCE: f64 = 1e-4;
/// How close to its threshold an entity's score must be for the two sides to emit it differently.
pub(crate) const THRESHOLD_TOLERANCE: f64 = 1e-3;

/// The threshold sets of a model's `config.json` (`tagger.thresholds`).
#[derive(Clone, Copy)]
enum Set {
    Balanced,
    Strict,
}

/// The four configurations the reference records: (key, threshold set, organizations).
const CONFIGS: [(&str, Set, bool); 4] = [
    ("balanced", Set::Balanced, false),
    ("balanced_org", Set::Balanced, true),
    ("strict", Set::Strict, false),
    ("strict_org", Set::Strict, true),
];

/// The thresholds of a set when the model's configuration leaves them out (the reference's own): `balanced` 0.80
/// and 0.85, `strict` 0.55 and 0.65.
const REFERENCE_FALLBACK: [NerThresholds; 2] =
    [NerThresholds { person: 0.80, org: 0.85 }, NerThresholds { person: 0.55, org: 0.65 }];

/// The tagger of a model directory and its thresholds in each set.
struct Model {
    classifier: Classifier,
    balanced: NerThresholds,
    strict: NerThresholds,
}

impl Model {
    fn open(dir: &Path, threads: Option<usize>) -> Result<Model, String> {
        let defaults = Options::default();
        let options = Options { threads: threads.unwrap_or(defaults.threads), ..defaults };
        let classifier = Classifier::with_options(dir, options).map_err(|e| e.to_string())?;
        let Some(tagger) = classifier.config().tagger.as_ref() else {
            return Err(format!("{}: the model has no tagger", dir.display()));
        };
        let with = |own: KindThresholds, base: NerThresholds| NerThresholds {
            person: own.person.unwrap_or(base.person),
            org: own.org.unwrap_or(base.org),
        };
        let balanced = with(tagger.thresholds.balanced, REFERENCE_FALLBACK[0]);
        let strict = with(tagger.thresholds.strict, REFERENCE_FALLBACK[1]);
        Ok(Model { classifier, balanced, strict })
    }

    fn thresholds(&self, set: Set) -> NerThresholds {
        match set {
            Set::Balanced => self.balanced,
            Set::Strict => self.strict,
        }
    }
}

/// One text as the engine tags and decodes it.
struct Line {
    tagged: Tagged,
    scored: Vec<Entity>,
    /// The emitted spans of each of [`CONFIGS`].
    emitted: Vec<Vec<Entity>>,
}

fn analyse(model: &Model, text: &str) -> Result<Line, String> {
    let prepared = ascii_digits(text);
    let tagged = Tagger::tag(&model.classifier, &prepared).map_err(|e| e.to_string())?;
    let chars: Vec<char> = prepared.chars().collect();
    let scored = decode(&chars, &tagged, model.strict, false).entities;
    let emitted =
        CONFIGS.iter().map(|&(_, set, org)| decode(&chars, &tagged, model.thresholds(set), org).kept).collect();
    Ok(Line { tagged, scored, emitted })
}

fn entity_json(e: &Entity) -> Value {
    let parts: Vec<Value> = e.parts.iter().map(|p| json!([p.start, p.end, p.kind.as_str()])).collect();
    json!([e.start, e.end, e.kind.as_str(), e.score, parts])
}

/// `ner-dump`: the engine's side for the corpus `paths`, written to `out`.
pub(crate) fn dump(model: &Path, threads: Option<usize>, paths: &[PathBuf], out: &Path) -> Result<(), String> {
    let model = Model::open(model, threads)?;
    let texts = corpus::load(paths)?;
    let rows = texts
        .par_iter()
        .map(|(set, i, text)| {
            let l = analyse(&model, text).map_err(|e| format!("{set} #{i}: {e}"))?;
            let tokens: Vec<Value> = l.tagged.tokens.iter().map(|t| json!([t.id, t.start, t.end])).collect();
            let probs: Vec<Value> = l.tagged.tokens.iter().map(|t| json!(t.probs)).collect();
            let mut entities = serde_json::Map::new();
            entities.insert("scored".into(), l.scored.iter().map(entity_json).collect());
            for ((key, _, _), spans) in CONFIGS.iter().zip(&l.emitted) {
                entities.insert((*key).into(), spans.iter().map(entity_json).collect());
            }
            let row = json!({"id": format!("{set}:{i}"), "text": text, "tokens": tokens, "probs": probs,
                "incomplete": !l.tagged.complete, "entities": entities});
            Ok(row.to_string() + "\n")
        })
        .collect::<Result<Vec<String>, String>>()?;
    std::fs::write(out, rows.concat()).map_err(|e| format!("{}: {e}", out.display()))?;
    eprintln!("{}: {} texts", out.display(), texts.len());
    Ok(())
}

/// A span as compared: (start, end, type, parts as JSON).
type Key = (usize, usize, String, String);

/// The key and score of a span `[start, end, type, score, parts]` (`scored` places and organisations have no
/// type or parts: `kind` gives the type).
fn key_of(v: &Value, kind: Option<&str>) -> Option<(Key, f64)> {
    let a = v.as_array()?;
    let n = |i: usize| a.get(i)?.as_u64().and_then(|x| usize::try_from(x).ok());
    let (kind, score, parts) = match kind {
        Some(k) => (k.to_owned(), a.get(2)?.as_f64()?, a.get(3)),
        None => (a.get(2)?.as_str()?.to_owned(), a.get(3)?.as_f64()?, a.get(4)),
    };
    let parts = match parts {
        Some(p) if p.as_array().is_some_and(|p| !p.is_empty()) => p.to_string(),
        _ => String::new(),
    };
    Some(((n(0)?, n(1)?, kind, parts), score))
}

fn engine_keys(spans: &[Entity]) -> BTreeMap<Key, f64> {
    spans.iter().filter_map(|e| key_of(&entity_json(e), None)).collect()
}

/// Agreement of the engine with the reference.
#[derive(Default)]
struct Report {
    texts: usize,
    token_texts: Vec<String>,
    incomplete: usize,
    tokens: usize,
    probabilities: usize,
    max_delta: f64,
    over: usize,
    scored_both: usize,
    scored_delta: f64,
    scored_one_side: usize,
    emitted_both: usize,
    classes: BTreeMap<String, usize>,
}

impl Report {
    fn failing(&self) -> usize {
        let classes: usize = self.classes.iter().filter(|(c, _)| !c.ends_with("near_threshold")).map(|(_, n)| n).sum();
        self.token_texts.len() + self.incomplete + self.over + classes
    }

    fn print(&self) {
        println!(
            "texts {}  with other decoder tokens {}  other completeness {}",
            self.texts,
            self.token_texts.len(),
            self.incomplete
        );
        for id in self.token_texts.iter().take(10) {
            println!("  other tokens: {id}");
        }
        println!(
            "tokens {}  probabilities {}  max |engine - reference| {:.2e}  over {PROBABILITY_TOLERANCE:e}: {}",
            self.tokens, self.probabilities, self.max_delta, self.over
        );
        println!(
            "scored entities on both sides {}  max score difference {:.2e}  on one side only {} (reported, not failed)",
            self.scored_both, self.scored_delta, self.scored_one_side
        );
        println!("emitted spans on both sides {}", self.emitted_both);
        println!("emitted span differences by configuration and class (only near_threshold is allowed):");
        if self.classes.is_empty() {
            println!("  none");
        }
        for (class, n) in &self.classes {
            println!("  {n:5}  {class}");
        }
    }

    /// The decoder tokens and their probabilities; false when the tokens differ.
    fn tokens(&mut self, id: &str, mine: &Tagged, theirs: &Value) -> bool {
        let num = |v: &Value| v.as_u64().and_then(|x| usize::try_from(x).ok());
        let kept: Vec<usize> =
            theirs["kept"].as_array().map(|a| a.iter().filter_map(num).collect()).unwrap_or_default();
        let ids = theirs["ids"].as_array();
        let offsets = theirs["offsets"].as_array();
        let reference: Option<Vec<(u64, usize, usize)>> = kept
            .iter()
            .map(|&k| {
                let o = offsets?.get(k + 1)?;
                Some((ids?.get(k + 1)?.as_u64()?, num(&o[0])?, num(&o[1])?))
            })
            .collect();
        let engine: Vec<(u64, usize, usize)> = mine.tokens.iter().map(|t| (u64::from(t.id), t.start, t.end)).collect();
        if reference.as_ref() != Some(&engine) {
            self.token_texts.push(id.to_owned());
            return false;
        }
        if theirs["incomplete"].as_bool() != Some(!mine.complete) {
            self.incomplete += 1;
        }
        self.tokens += engine.len();
        let probs = &theirs["probs"];
        for (t, &k) in mine.tokens.iter().zip(&kept) {
            for (h, p) in t.probs.iter().enumerate() {
                for (g, &x) in p.iter().enumerate() {
                    let d = probs[k][h][g].as_f64().map_or(f64::INFINITY, |y| (f64::from(x) - y).abs());
                    self.probabilities += 1;
                    self.max_delta = self.max_delta.max(d);
                    if d > PROBABILITY_TOLERANCE {
                        self.over += 1;
                    }
                }
            }
        }
        true
    }

    fn scored(&mut self, mine: &[Entity], theirs: &Value) {
        let m = engine_keys(mine);
        let mut r: BTreeMap<Key, f64> = BTreeMap::new();
        for kind in ["PERSON", "ORGANIZATION", "LOCATION"] {
            let typed = (kind != "PERSON").then_some(kind);
            for v in theirs[kind].as_array().into_iter().flatten() {
                let span = if kind == "PERSON" {
                    let a = v.as_array();
                    a.and_then(|a| key_of(&json!([a.first(), a.get(1), "PERSON", a.get(2), a.get(3)]), None))
                } else {
                    key_of(v, typed)
                };
                r.extend(span);
            }
        }
        for (k, s) in &m {
            match r.get(k) {
                Some(t) => {
                    self.scored_both += 1;
                    self.scored_delta = self.scored_delta.max((s - t).abs());
                }
                None => self.scored_one_side += 1,
            }
        }
        self.scored_one_side += r.keys().filter(|k| !m.contains_key(*k)).count();
    }

    fn emitted(&mut self, config: &str, mine: &[Entity], theirs: &Value, thresholds: NerThresholds) {
        let threshold = |kind: &str| if kind == "PERSON" { thresholds.person } else { thresholds.org };
        let near = |k: &Key, score: f64| (score - threshold(&k.2)).abs() <= THRESHOLD_TOLERANCE;
        let m = engine_keys(mine);
        let r: BTreeMap<Key, f64> =
            theirs.as_array().map(|a| a.iter().filter_map(|v| key_of(v, None)).collect()).unwrap_or_default();
        let mut class = |side: &str, k: &Key, score: f64| {
            let what = if near(k, score) { "near_threshold" } else { side };
            *self.classes.entry(format!("{config} {what}")).or_default() += 1;
        };
        for (k, s) in &m {
            if r.contains_key(k) {
                self.emitted_both += 1;
            } else {
                class("engine_only", k, *s);
            }
        }
        for (k, s) in r.iter().filter(|(k, _)| !m.contains_key(*k)) {
            class("reference_only", k, *s);
        }
    }
}

/// `ner-parity`: the engine against the reference file `reference`; the number of failing differences.
pub(crate) fn parity(model: &Path, threads: Option<usize>, reference: &Path) -> Result<usize, String> {
    let model = Model::open(model, threads)?;
    let raw = std::fs::read_to_string(reference).map_err(|e| format!("{}: {e}", reference.display()))?;
    let rows: Vec<Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).map_err(|e| format!("{}: {e}", reference.display())))
        .collect::<Result<_, _>>()?;
    let lines = rows
        .par_iter()
        .map(|row| {
            let id = row["id"].to_string();
            let text = row["text"].as_str().ok_or_else(|| format!("{}: {id} has no text", reference.display()))?;
            analyse(&model, text).map_err(|e| format!("{id}: {e}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut report = Report { texts: rows.len(), ..Report::default() };
    for (mine, theirs) in lines.iter().zip(&rows) {
        if !report.tokens(&theirs["id"].to_string(), &mine.tagged, theirs) {
            continue;
        }
        report.scored(&mine.scored, &theirs["entities"]["scored"]);
        for ((key, set, _), spans) in CONFIGS.iter().zip(&mine.emitted) {
            report.emitted(key, spans, &theirs["entities"][*key], model.thresholds(*set));
        }
    }
    report.print();
    Ok(report.failing())
}
