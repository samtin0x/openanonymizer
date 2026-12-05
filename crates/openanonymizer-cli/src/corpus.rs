//! Text corpora for the golden gate, dumps and benchmarks, read at run time and never stored in the repository.
//!
//! A corpus is one or more files, each either
//! - JSON Lines (`.jsonl`): one object per line with a `"text"` field, or
//! - JSON (`.json`): an array of objects with a `"text"` field (or of plain strings), or a single such object.
//!
//! Files come from `--corpus PATH` options, or from an environment variable holding a path list (`:`-separated on
//! Unix, `;` on Windows, as `PATH`). A text is keyed by its set name, the file stem, and its index in the file.
use serde_json::Value;
use std::io::BufRead;
use std::path::{Path, PathBuf};

/// Environment variable with the corpus files of `dump`.
pub(crate) const CORPUS_ENV: &str = "OPENANONYMIZER_CORPUS";
/// Environment variable with the benchmark corpus files (falls back to [`CORPUS_ENV`]'s first file).
pub(crate) const BENCH_ENV: &str = "OPENANONYMIZER_BENCH_CORPUS";

/// One text of a corpus: (set name, index in its file, text).
pub(crate) type Entry = (String, usize, String);

/// The benchmark corpus: --corpus, else `OPENANONYMIZER_BENCH_CORPUS`, else the first file of
/// `OPENANONYMIZER_CORPUS`.
pub(crate) fn bench_paths(explicit: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    paths(explicit, BENCH_ENV).or_else(|_| {
        let p = paths(&[], CORPUS_ENV)
            .map_err(|_| format!("no corpus given: pass --corpus PATH, or set {BENCH_ENV} (or {CORPUS_ENV})"))?;
        Ok(p.into_iter().take(1).collect())
    })
}

/// The corpus files: `explicit` when given, else the path list in `env`, else an error naming both.
pub(crate) fn paths(explicit: &[PathBuf], env: &str) -> Result<Vec<PathBuf>, String> {
    if !explicit.is_empty() {
        return Ok(explicit.to_vec());
    }
    match std::env::var_os(env) {
        Some(v) if !v.is_empty() => Ok(std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()).collect()),
        _ => Err(format!("no corpus given: pass --corpus PATH (repeatable) or set {env} to a list of corpus files")),
    }
}

/// Every text of every file, in order.
pub(crate) fn load(paths: &[PathBuf]) -> Result<Vec<Entry>, String> {
    let mut out = vec![];
    for p in paths {
        out.extend(load_file(p)?);
    }
    Ok(out)
}

/// The texts alone, in order.
pub(crate) fn load_texts(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    Ok(load(paths)?.into_iter().map(|(_, _, text)| text).collect())
}

fn load_file(path: &Path) -> Result<Vec<Entry>, String> {
    let name = path.file_stem().map_or_else(|| "corpus".to_string(), |s| s.to_string_lossy().into_owned());
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text_of = |v: &Value, i: usize| -> Result<String, String> {
        v.as_str()
            .or_else(|| v["text"].as_str())
            .map(str::to_string)
            .ok_or_else(|| format!("{}: record {i} has no \"text\" string", path.display()))
    };
    let mut out = vec![];
    if path.extension().is_some_and(|e| e == "jsonl") {
        let f = std::fs::File::open(path).map_err(|e| err(&e))?;
        for (i, line) in std::io::BufReader::new(f).lines().enumerate() {
            let line = line.map_err(|e| err(&e))?;
            let v: Value = serde_json::from_str(&line).map_err(|e| err(&e))?;
            out.push((name.clone(), i, text_of(&v, i)?));
        }
    } else {
        let raw = std::fs::read_to_string(path).map_err(|e| err(&e))?;
        let v: Value = serde_json::from_str(&raw).map_err(|e| err(&e))?;
        match &v {
            Value::Array(rows) => {
                for (i, r) in rows.iter().enumerate() {
                    out.push((name.clone(), i, text_of(r, i)?));
                }
            }
            Value::Object(_) => out.push((name.clone(), 0, text_of(&v, 0)?)),
            _ => {
                return Err(format!(
                    "{}: expected a JSON array of records or a single record with a \"text\" field",
                    path.display()
                ))
            }
        }
    }
    Ok(out)
}
