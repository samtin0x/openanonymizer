//! The options the commands share: argument splitting, the person finders, the mode, the replacements and the
//! step-limit policy.
use openanonymizer_core::{
    LimitPolicy, NamesModel, NerThresholds, Redactor, RedactorBuilder, Replace, SurrogateProfile,
};
use std::ffi::OsString;
use std::path::PathBuf;

/// Pull every `--corpus PATH` out of the arguments.
pub(crate) fn split_corpus(args: &[String]) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let mut corpus = vec![];
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--corpus" {
            corpus.push(PathBuf::from(it.next().ok_or("--corpus needs a path")?));
        } else if let Some(p) = a.strip_prefix("--corpus=") {
            corpus.push(PathBuf::from(p));
        } else {
            rest.push(a.clone());
        }
    }
    Ok((corpus, rest))
}

/// The value of `--NAME N` (or `--NAME=N`) as a number, and the arguments without it.
pub(crate) fn take_number(args: &[String], name: &str) -> Result<(Option<usize>, Vec<String>), String> {
    let mut value = None;
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let raw = if a == name {
            Some(it.next().ok_or_else(|| format!("{name} needs a number"))?.as_str())
        } else {
            a.strip_prefix(name).and_then(|v| v.strip_prefix('='))
        };
        match raw {
            Some(v) => value = Some(v.parse().map_err(|_| format!("{name}: expected a number, got {v:?}"))?),
            None => rest.push(a.clone()),
        }
    }
    Ok((value, rest))
}

/// Whether `flag` is among the arguments, and the arguments without it.
pub(crate) fn take_flag(args: &[String], flag: &str) -> (bool, Vec<String>) {
    let rest: Vec<String> = args.iter().filter(|a| *a != flag).cloned().collect();
    (rest.len() < args.len(), rest)
}

pub(crate) fn arg<'a>(args: &'a [String], i: usize, name: &str) -> Result<&'a str, String> {
    args.get(i).map(String::as_str).ok_or_else(|| format!("missing argument {name}"))
}

/// The person-finder options of `args` (`--no-names`, `--quasi`, `--special`) as a builder, and the
/// other arguments.
pub(crate) fn categories_from(args: &[String]) -> (RedactorBuilder, Vec<String>) {
    let (no_names, args) = take_flag(args, "--no-names");
    let (quasi, args) = take_flag(&args, "--quasi");
    let (special, args) = take_flag(&args, "--special");
    (Redactor::builder().names(!no_names).quasi(quasi).special(special), args)
}

/// `b` with the mode options (`--mode`, `--judge-model DIR`, `--judge-threads N`, `--names-model SETTING`,
/// `--ner-thresholds PERSON,ORG`, and `--strict`, the strict rule switches alone) of `args`, and the other
/// arguments.
pub(crate) fn mode_from(args: &[String], mut b: RedactorBuilder) -> Result<(RedactorBuilder, Vec<String>), String> {
    let (strict, args) = take_flag(args, "--strict");
    let (mode, args) = take_value(&args, "--mode")?;
    let (model, args) = take_value(&args, "--judge-model")?;
    let (threads, args) = take_number(&args, "--judge-threads")?;
    let (names_model, args) = take_value(&args, "--names-model")?;
    let (thresholds, args) = take_value(&args, "--ner-thresholds")?;
    b = b.strict(strict);
    if let Some(m) = names_model {
        b = b.names_model(
            NamesModel::from_name(&m)
                .ok_or_else(|| format!("--names-model: expected \"auto\", \"always\" or \"off\", got {m:?}"))?,
        );
    }
    if let Some(t) = thresholds {
        b = b.ner_thresholds(ner_thresholds(&t)?);
    }
    if let Some(m) = mode {
        b = b.mode(m.parse().map_err(|e: openanonymizer_core::Error| format!("--mode: {e}"))?);
    }
    if let Some(dir) = model {
        b = b.judge_model(dir);
    }
    if let Some(n) = threads {
        if n == 0 {
            return Err("--judge-threads: expected at least 1".into());
        }
        b = b.judge_threads(n);
    }
    Ok((b, args))
}

/// The name tagger's thresholds of `--ner-thresholds PERSON,ORG`: two probabilities.
pub(crate) fn ner_thresholds(list: &str) -> Result<NerThresholds, String> {
    let bad = || format!("--ner-thresholds: expected two probabilities such as 0.8,0.85, got {list:?}");
    let v: Vec<f64> = list.split(',').map(|x| x.trim().parse::<f64>().map_err(|_| bad())).collect::<Result<_, _>>()?;
    match v[..] {
        [person, org] if (0.0..=1.0).contains(&person) && (0.0..=1.0).contains(&org) => {
            Ok(NerThresholds { person, org })
        }
        _ => Err(bad()),
    }
}

/// The environment variable that names the ONNX Runtime library (read by the model crate).
const RUNTIME_ENV: &str = "ORT_DYLIB_PATH";

/// The ONNX Runtime library next to `exe` (symbolic links resolved), unless `env` names one.
fn runtime_beside(exe: Option<PathBuf>, env: Option<OsString>) -> Option<PathBuf> {
    if env.is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let exe = std::fs::canonicalize(exe?).ok()?;
    let name = format!("{}onnxruntime{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let library = exe.parent()?.join(name);
    library.is_file().then_some(library)
}

/// `b` with the ONNX Runtime library next to this executable, as the release archives ship it, when the variable
/// [`RUNTIME_ENV`] is unset or empty and that file exists. Otherwise `b` as it is: the model crate then reads the
/// variable, the model directory and the system's search path.
pub(crate) fn process_runtime(b: RedactorBuilder) -> RedactorBuilder {
    match runtime_beside(std::env::current_exe().ok(), std::env::var_os(RUNTIME_ENV)) {
        Some(library) => b.onnxruntime(library),
        None => b,
    }
}

/// A comma-separated list of thread counts, each at least 1.
pub(crate) fn thread_counts(list: &str) -> Result<Vec<usize>, String> {
    list.split(',')
        .map(|n| match n.trim().parse::<usize>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!("--threads: expected thread counts such as 1,4,8, got {list:?}")),
        })
        .collect()
}

/// The value of `--NAME VALUE` (or `--NAME=VALUE`), and the arguments without it.
pub(crate) fn take_value(args: &[String], name: &str) -> Result<(Option<String>, Vec<String>), String> {
    let mut value = None;
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == name {
            value = Some(it.next().ok_or_else(|| format!("{name} needs a value"))?.clone());
        } else if let Some(v) = a.strip_prefix(name).and_then(|v| v.strip_prefix('=')) {
            value = Some(v.to_owned());
        } else {
            rest.push(a.clone());
        }
    }
    Ok((value, rest))
}

pub(crate) fn limit_policy(name: &str) -> Result<LimitPolicy, String> {
    LimitPolicy::from_name(name).ok_or_else(|| format!("--on-limit: expected mask, refuse or report, got {name:?}"))
}

/// `b` with the replacement options (`--placeholder-key-file PATH`, `--placeholder-length N`, `--replace MODE`,
/// `--surrogate-profile PROFILE`, `--release-id ID`, `--recipient NAME`) of `args`, and the other arguments.
pub(crate) fn placeholders_from(
    args: &[String],
    mut b: RedactorBuilder,
) -> Result<(RedactorBuilder, Vec<String>), String> {
    let (key_file, args) = take_value(args, "--placeholder-key-file")?;
    let (length, args) = take_number(&args, "--placeholder-length")?;
    let (replace, args) = take_value(&args, "--replace")?;
    let (profile, args) = take_value(&args, "--surrogate-profile")?;
    let (release, args) = take_value(&args, "--release-id")?;
    let (recipient, args) = take_value(&args, "--recipient")?;
    if release.is_some() && key_file.is_none() {
        return Err("--release-id scopes the key of --placeholder-key-file, which is missing".into());
    }
    if let Some(path) = key_file {
        let key = read_key(&path)?;
        if key.len() < openanonymizer_core::MIN_SURROGATE_KEY_BYTES {
            eprintln!(
                "warning: --placeholder-key-file {path}: {} bytes; use 32 random bytes, a short key can be guessed",
                key.len()
            );
        }
        b = b.placeholder_key(key);
    }
    match (release, recipient) {
        (Some(release), recipient) => b = b.key_scope(recipient.as_deref().unwrap_or(""), &release),
        (None, Some(_)) => return Err("--recipient needs --release-id".into()),
        (None, None) => {}
    }
    if let Some(name) = replace {
        let replace = Replace::from_name(&name)
            .ok_or_else(|| format!("--replace: expected placeholder, keyed or surrogate, got {name:?}"))?;
        b = b.replace(replace);
    }
    if let Some(name) = profile {
        let profile: SurrogateProfile =
            name.parse().map_err(|e: openanonymizer_core::Error| format!("--surrogate-profile: {e}"))?;
        b = b.surrogate_profile(profile);
    }
    if let Some(n) = length {
        let lengths = openanonymizer_core::PLACEHOLDER_LENGTHS;
        if !lengths.contains(&n) {
            return Err(format!("--placeholder-length: expected {} to {}, got {n}", lengths.start(), lengths.end()));
        }
        b = b.placeholder_length(n);
    }
    Ok((b, args))
}

/// The placeholder key in the file at `path`: every byte of it. An empty file is an error.
fn read_key(path: &str) -> Result<Vec<u8>, String> {
    let key = std::fs::read(path).map_err(|e| format!("--placeholder-key-file {path}: {e}"))?;
    if key.is_empty() {
        return Err(format!("--placeholder-key-file {path}: the file is empty"));
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_number_option_is_taken_in_both_spellings() {
        let (n, rest) =
            take_number(&args(&["--json", "--max-input-bytes", "64", "f.txt"]), "--max-input-bytes").unwrap();
        assert_eq!((n, rest), (Some(64), args(&["--json", "f.txt"])));
        let (n, rest) = take_number(&args(&["--max-input-bytes=7"]), "--max-input-bytes").unwrap();
        assert_eq!((n, rest), (Some(7), vec![]));
        assert_eq!(take_number(&args(&["f.txt"]), "--max-input-bytes").unwrap(), (None, args(&["f.txt"])));
        assert!(take_number(&args(&["--max-input-bytes"]), "--max-input-bytes").is_err());
        assert!(take_number(&args(&["--max-input-bytes", "-1"]), "--max-input-bytes").is_err());
    }

    #[test]
    fn ner_thresholds_are_two_probabilities() {
        assert_eq!(ner_thresholds("0.8, 0.85").unwrap(), NerThresholds { person: 0.8, org: 0.85 });
        for bad in ["0.8", "0.8,0.9,1", "x,0.5", "1.5,0.5", ""] {
            assert!(ner_thresholds(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_name_options_are_taken() {
        let (b, rest) = categories_from(&args(&["--no-names", "f.txt"]));
        assert_eq!(rest, args(&["f.txt"]));
        assert!(!b.build().names());
        let (b, rest) = mode_from(&args(&["--names-model", "off", "x"]), Redactor::builder()).unwrap();
        assert_eq!(rest, args(&["x"]));
        assert_eq!(b.build().names_model(), NamesModel::Off);
        assert!(mode_from(&args(&["--names-model", "never"]), Redactor::builder()).is_err());
    }

    #[test]
    fn thread_counts_are_positive() {
        assert_eq!(thread_counts("1, 4,8").unwrap(), [1, 4, 8]);
        assert!(thread_counts("1,0").is_err() && thread_counts("x").is_err());
    }

    #[test]
    fn the_runtime_next_to_the_executable_is_used_unless_the_variable_names_one() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-cli-runtime-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("openanonymizer");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(runtime_beside(Some(exe.clone()), None), None, "no library next to it");
        let name = format!("{}onnxruntime{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        std::fs::write(dir.join(&name), "").unwrap();
        let library = std::fs::canonicalize(&dir).unwrap().join(&name);
        assert_eq!(runtime_beside(Some(exe.clone()), None), Some(library.clone()));
        assert_eq!(runtime_beside(Some(exe.clone()), Some("".into())), Some(library), "an empty variable is unset");
        assert_eq!(runtime_beside(Some(exe.clone()), Some("/opt/ort/libonnxruntime.so".into())), None);
        assert_eq!(runtime_beside(None, None), None, "no executable path");
        assert_eq!(runtime_beside(Some(dir.join("missing")), None), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
