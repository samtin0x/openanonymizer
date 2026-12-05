//! `openanonymizer`: redact text from the command line, and the developer commands behind the golden gate
//! (`tools/run_golden.sh`), the bindings smoke test and the benchmarks.
mod bench;
mod corpus;
#[cfg(feature = "count-alloc")]
mod count_alloc;
mod golden;
mod ner;
mod options;
mod outputs;
mod patterns;

use openanonymizer_core::Mapping;
use openanonymizer_core::{Redactor, RedactorBuilder};
use options::{
    arg, categories_from, limit_policy, mode_from, placeholders_from, process_runtime, split_corpus, take_flag,
    take_number, take_value, thread_counts,
};
use outputs::Outputs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
openanonymizer: rules-first PII detection and redaction

Usage:
  openanonymizer redact [--json] [MODE] [--max-input-bytes N] [--on-limit POLICY] [PLACEHOLDERS] [OUTPUTS]
                        [FILE]
                                             redact FILE (or stdin): the redacted text, or the JSON result
  openanonymizer messages [MODE] [--no-cross-message] [--max-input-bytes N] [--on-limit POLICY]
                          [PLACEHOLDERS] [--manifest-out PATH] [--with-originals] [FILE]
                                             redact the chat request (a JSON array of messages) in FILE (or stdin):
                                             the redacted messages, findings and placeholders as JSON;
                                             --no-cross-message: no values split across two user messages
  openanonymizer json [MODE] [PLACEHOLDERS] [OUTPUTS] TEXTS.json
                                             one JSON result per text of a JSON list of strings; with
                                             --release-out and --mapping-out, one release per line and one
                                             mapping for all the texts instead
  openanonymizer model download [--cache-dir DIR]
                                             download the model of full mode into the
                                             cache, unless it is there, check every file's SHA-256 and print
                                             its directory: <cache>/judge/<revision>/, where <cache> is DIR,
                                             else OPENANONYMIZER_CACHE_DIR, else openanonymizer/ in the
                                             platform's cache directory
  openanonymizer model path [--cache-dir DIR]
                                             print the cache directory of the model; exit status 5 when
                                             it does not hold the model (checked) yet
  openanonymizer version                     print the version

  Person finders (every command): --no-names turns off people's names (PERSON, on by default, in every mode);
  --quasi and --special turn on the quasi-identifiers (QUASI_*) and special categories (SPECIAL_*) of
  labelled fields. The names of companies and organisations (ORGANIZATION) are always found.
  MODE: --mode fast|full [--judge-model DIR] [--judge-threads N] [--names-model SETTING]
        [--ner-thresholds PERSON,ORG]
      fast (default): the rules alone. full: also the judge model on the shapes the rules left
      uncovered (digit runs, letter-and-digit codes, street names), and its name tagger (--names-model).
      (The former names precise, strict and balanced are refused.) The judge model directory (tokenizer.json and
      model_int8.onnx) is --judge-model DIR, else OPENANONYMIZER_JUDGE_DIR, else the published model
      (huggingface.co/openanonymizer/openanonymizer-model) in the cache, downloaded on first use and checked
      by SHA-256: the cache is OPENANONYMIZER_CACHE_DIR, else openanonymizer/ in the platform's cache
      directory (see `model download`); OPENANONYMIZER_OFFLINE=1 turns downloading off. --judge-threads N: the
      threads it runs on (default: the cores, at most 8). --strict: the strict rule switches, not a mode
      (checksum-valid numbers without a label, unlabelled credentials by their entropy), in either mode.
      A judge model whose config.json describes a tagger also finds people's names and organisations in
      running text: --names-model auto (default): the tagger whenever the model has one (a model without
      one runs the judge alone); off: names and organisations from the rules alone; always: fail without one. --ner-thresholds PERSON,ORG: the least
      score of a name and of an organisation (default: the model's calibration, else 0.80,0.85).
      The judge runs on Microsoft's ONNX Runtime library: ORT_DYLIB_PATH, else the library next to this
      executable (the release archives ship it), else the one in the model directory, else the system's.
  --max-input-bytes N: the largest input accepted, in UTF-8 bytes (default: 10 MiB).
  --on-limit POLICY: what to do when a rule reaches its step limit and the scan of a text stops early:
      mask (default): replace the whole text with <UNSCANNED_n>; refuse: write nothing;
      report: write what was found (the JSON says \"complete\": false).
  PLACEHOLDERS: [--placeholder-key-file PATH [--placeholder-length N] [--release-id ID [--recipient NAME]]]
               [--replace MODE] [--surrogate-profile PROFILE]
      --placeholder-key-file: keyed placeholders <TYPE_hex> instead of <TYPE_n>: hex is the HMAC-SHA256 of the
      type and value under the key (every byte of the file, a trailing newline included), cut to N hex digits
      (8 to 16, default 12). The same value gets the same placeholder in every run with the same key. Use 32
      random bytes; surrogates refuse a key under 16 bytes.
      --release-id ID [--recipient NAME]: scope the key to one release for one recipient (HMAC of the key, the
      recipient and the release id), so releases made with one key cannot be joined; without it the manifest
      records the key as cross-release.
      --replace placeholder|keyed|surrogate: numbered placeholders (default), keyed ones (needs the key file;
      the default with one), or surrogates: fake values of the same type, country and layout (phones, IBANs,
      cards, checksummed person IDs, e-mails, profile URLs, IPs, MACs, IMEIs, secrets; dates of birth become
      the year, QUASI_AGE a ten-year band, both 90+ top-coded), placeholders for every other type. With the key
      file the same value gets the same surrogate in every run; without, the key is random per text.
      --surrogate-profile invalid|valid: invalid (default) keeps the layout but makes values invalid (wrong
      check digits, numbers outside the plan or NANP 555-01xx, documentation IPs, .example domains); valid
      makes them valid, so one may belong to a real person. (The former names strict and utility are refused.)
  OUTPUTS: --release-out PATH  the JSON result without the original values (offsets into the redacted text)
           --mapping-out PATH  the mapping (replacement -> original value), a file readable by its owner only:
                               keep it apart from the release
           --manifest-out PATH the run manifest: options, key fingerprint, per-type counts and what the
                               replacements keep; no values
           --with-originals    print original values next to their surrogates (redact --json, json,
                               messages): refused in surrogate mode without it

Exit status: 0 on success, 2 on a usage, input or I/O error, 3 when the input is larger than
--max-input-bytes (nothing is written), 4 when a scan stopped early (the output follows --on-limit);
1 when golden-check finds a difference; 5 when the judge model is missing or fails; 6 when the model
cannot be downloaded or a downloaded file fails its SHA-256 check.

Developer commands (golden gate, benchmarks):
  openanonymizer golden-check [--dir DIR] [--corpus PATH]...
                                             compare the engine with the expected outputs of a golden directory
                                             (fast mode with and without --strict, chat requests;
                                             full mode when the directory records it); differences are
                                             counted by type
  openanonymizer golden-update [--dir DIR] [--corpus PATH]...
                                             rewrite those expected outputs with the engine's, after a deliberate
                                             change of behaviour
  openanonymizer dump [--corpus PATH]... [MODE] OUT.jsonl
                                             analyse a corpus, one line of spans per text (the golden format)
  openanonymizer bench [--corpus PATH]... [--cold] [MODE] [--threads N,N,...]
                                             per-text latency (first pass and steady state) and batch
                                             throughput on 1, 4 and all cores (or the --threads list; in
                                             full mode the judge runs on as many threads);
                                             --cold skips the warm-up
  openanonymizer profile [--corpus PATH]... [N]
                                             single-thread pass over N texts (default 2000; set
                                             OPENANONYMIZER_RX_STATS=1 for per-pattern timings)
  openanonymizer loop [--corpus PATH]... [PASSES] [THREADS]
                                             steady state: warm-up and one untimed pass, then PASSES passes on
                                             THREADS threads (default 5, 1); for profilers and /usr/bin/time
  openanonymizer stats [--corpus PATH]... [MODE]
                                             time and calls per pipeline stage, candidate counts and regex
                                             compile time per family (Redactor::analyze_with_stats)
  openanonymizer allocs [--corpus PATH]...   allocation calls and bytes per text (build with --features count-alloc)
  openanonymizer ner-dump [--corpus PATH]... --judge-model DIR OUT.jsonl
                                             the name tagger's tokens, probabilities and entities per text, scored
                                             and as each judge mode emits them, with organisations off and on
  openanonymizer ner-parity --judge-model DIR REFERENCE.jsonl
                                             tag the texts of a reference dump and compare:
                                             tokens identical, probabilities within 1e-4, emitted spans identical
                                             but near a threshold; exit status 1 on a difference
  openanonymizer patterns                    the engine every rule compiles to
  openanonymizer prefixes NAME               the literal prefixes every match of rule NAME starts with

The golden directory (never stored in the repository) is --dir, else OPENANONYMIZER_GOLDEN_DIR; its manifest.json
names the corpus files, which --corpus overrides. Corpora are JSON Lines or JSON files with a \"text\" field per
record. Without --corpus, `dump` reads the path list in OPENANONYMIZER_CORPUS and `bench` / `profile` / `loop` /
`stats` / `allocs` the one in OPENANONYMIZER_BENCH_CORPUS (falling back to the first file of OPENANONYMIZER_CORPUS).
";

/// Texts of a `profile` pass without N.
const PROFILE_TEXTS: usize = 2000;
/// Passes and threads of `loop` without PASSES and THREADS.
const LOOP_PASSES: usize = 5;
const LOOP_THREADS: usize = 1;

/// Exit status of a golden check that found differences.
const EXIT_DIFFERENT: u8 = 1;
/// Exit status of a usage, input or I/O error.
const EXIT_USAGE: u8 = 2;
/// Exit status of an input over `--max-input-bytes`.
const EXIT_TOO_LARGE: u8 = 3;
/// Exit status of a scan that stopped early at a rule's step limit.
const EXIT_INCOMPLETE: u8 = 4;
/// Exit status of a judge model that is missing or fails.
const EXIT_JUDGE: u8 = 5;
/// Exit status of a model that cannot be downloaded, or whose download fails its check.
const EXIT_DOWNLOAD: u8 = 6;

/// Why a command failed, and the exit status that reports it.
#[derive(Debug)]
struct Failure {
    status: u8,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure { status: EXIT_USAGE, message }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Failure {
        Failure::from(message.to_owned())
    }
}

impl From<openanonymizer_core::Error> for Failure {
    fn from(e: openanonymizer_core::Error) -> Failure {
        let status = match e {
            openanonymizer_core::Error::InputTooLarge { .. } => EXIT_TOO_LARGE,
            openanonymizer_core::Error::Incomplete => EXIT_INCOMPLETE,
            openanonymizer_core::Error::JudgeModel { .. } | openanonymizer_core::Error::Judge { .. } => EXIT_JUDGE,
            openanonymizer_core::Error::ModelDownload { .. } => EXIT_DOWNLOAD,
            _ => EXIT_USAGE,
        };
        Failure { status, message: e.to_string() }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { status, message }) => {
            if status == EXIT_USAGE {
                eprintln!("error: {message}\n\nRun `openanonymizer --help` for usage.");
            } else {
                eprintln!("error: {message}");
            }
            ExitCode::from(status)
        }
    }
}

fn run(args: &[String]) -> Result<(), Failure> {
    let Some((cmd, rest)) = args.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    let (corpus, rest) = split_corpus(rest)?;
    let (base, rest) = categories_from(&rest);
    let base = process_runtime(base);
    match cmd.as_str() {
        "json" => json_command(&base, &rest),
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "-V" | "--version" | "version" => {
            println!("openanonymizer {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "redact" => redact(&base, &rest),
        "messages" => messages(&base, &rest),
        "dump" => {
            let (b, rest) = mode_from(&rest, base.clone())?;
            Ok(dump(&corpus::paths(&corpus, corpus::CORPUS_ENV)?, arg(&rest, 0, "OUT.jsonl")?, &b.try_build()?)?)
        }
        "golden-check" => golden_check(&rest, &corpus, &base),
        "golden-update" => {
            let (dir, _) = take_value(&rest, "--dir")?;
            Ok(golden::update(dir.as_deref(), &corpus, &base)?)
        }
        "bench" => {
            let (cold, rest) = take_flag(&rest, "--cold");
            let (threads, rest) = take_value(&rest, "--threads")?;
            let (b, _) = mode_from(&rest, base.clone())?;
            let threads = threads.map(|t| thread_counts(&t)).transpose()?;
            Ok(bench::bench(&corpus::bench_paths(&corpus)?, cold, &b, threads.as_deref())?)
        }
        "profile" | "loop" | "stats" | "allocs" => measure(cmd, &rest, &corpus, &base),
        "model" => model(&rest),
        "ner-dump" | "ner-parity" => ner(cmd, &rest, &corpus),
        "patterns" => Ok(patterns::run()?),
        "prefixes" => Ok(patterns::prefixes(arg(&rest, 0, "NAME")?)?),
        other => Err(format!("unknown command {other:?}").into()),
    }
}

/// `model download` and `model path`: the model in the cache (`--cache-dir DIR`, else the environment's).
fn model(args: &[String]) -> Result<(), Failure> {
    let (cache_dir, rest) = take_value(args, "--cache-dir")?;
    let cache_dir = cache_dir.map(PathBuf::from);
    let (sub, extra) = rest.split_first().ok_or("model: expected `download` or `path`")?;
    if let Some(a) = extra.first() {
        return Err(format!("model {sub}: unexpected argument {a:?}").into());
    }
    match sub.as_str() {
        "download" => {
            let dir = openanonymizer_core::download_model(cache_dir.as_deref())?;
            println!("{}", dir.display());
            Ok(())
        }
        "path" => {
            let dir = openanonymizer_core::model_cache_dir(cache_dir.as_deref())?;
            println!("{}", dir.display());
            match openanonymizer_core::cached_model(cache_dir.as_deref())? {
                Some(_) => Ok(()),
                None => Err(Failure {
                    status: EXIT_JUDGE,
                    message: "the model is not in this directory yet: run `openanonymizer model download`".to_owned(),
                }),
            }
        }
        other => Err(format!("model: unknown subcommand {other:?}, expected `download` or `path`").into()),
    }
}

/// `ner-dump` and `ner-parity`: the name tagger of `--judge-model DIR` (else `OPENANONYMIZER_JUDGE_DIR`).
fn ner(cmd: &str, args: &[String], corpus: &[PathBuf]) -> Result<(), Failure> {
    let (model, args) = take_value(args, "--judge-model")?;
    let (threads, args) = take_number(&args, "--judge-threads")?;
    let model = model.or_else(|| std::env::var(openanonymizer_core::JUDGE_DIR_ENV).ok()).ok_or_else(|| {
        format!("{cmd}: give the model directory (--judge-model DIR or {})", openanonymizer_core::JUDGE_DIR_ENV)
    })?;
    let model = PathBuf::from(model);
    if cmd == "ner-dump" {
        let out = PathBuf::from(arg(&args, 0, "OUT.jsonl")?);
        return Ok(ner::dump(&model, threads, &corpus::paths(corpus, corpus::CORPUS_ENV)?, &out)?);
    }
    match ner::parity(&model, threads, &PathBuf::from(arg(&args, 0, "REFERENCE.jsonl")?))? {
        0 => Ok(()),
        n => Err(Failure { status: EXIT_DIFFERENT, message: format!("ner parity failed: {n} differences") }),
    }
}

/// The measuring commands: `profile`, `loop`, `stats` and `allocs`.
fn measure(cmd: &str, rest: &[String], corpus: &[PathBuf], base: &RedactorBuilder) -> Result<(), Failure> {
    match cmd {
        "profile" => {
            let n = match rest.first() {
                Some(s) => s.parse().map_err(|_| format!("profile: N must be a number, got {s:?}"))?,
                None => PROFILE_TEXTS,
            };
            Ok(bench::profile(&base.clone().try_build()?, &corpus::bench_paths(corpus)?, n)?)
        }
        "loop" => {
            let num = |i: usize, default: usize| match rest.get(i) {
                Some(s) => s.parse().map_err(|_| format!("loop: expected a number, got {s:?}")),
                None => Ok(default),
            };
            Ok(bench::steady(
                &base.clone().try_build()?,
                &corpus::bench_paths(corpus)?,
                num(0, LOOP_PASSES)?,
                num(1, LOOP_THREADS)?,
            )?)
        }
        "stats" => {
            let (b, _) = mode_from(rest, base.clone())?;
            Ok(bench::stats(&b.try_build()?, &corpus::bench_paths(corpus)?)?)
        }
        #[cfg(feature = "count-alloc")]
        "allocs" => Ok(bench::allocs(&base.clone().try_build()?, &corpus::bench_paths(corpus)?)?),
        #[cfg(not(feature = "count-alloc"))]
        "allocs" => Err("allocs needs a build with `--features count-alloc`".into()),
        _ => Err(format!("unknown command {cmd:?}").into()),
    }
}

/// `golden-check`: a check that finds differences fails with `EXIT_DIFFERENT`.
fn golden_check(args: &[String], corpus: &[PathBuf], base: &RedactorBuilder) -> Result<(), Failure> {
    let (dir, _) = take_value(args, "--dir")?;
    let failures = golden::check(dir.as_deref(), corpus, base)?;
    if failures.is_empty() {
        return Ok(());
    }
    Err(Failure { status: EXIT_DIFFERENT, message: format!("golden check failed: {}", failures.join("; ")) })
}

/// The text of `file`, or of stdin without one. More than `limit` bytes fails with `EXIT_TOO_LARGE` without
/// reading past the limit.
fn read_input(file: Option<&String>, limit: usize) -> Result<String, Failure> {
    let (name, reader): (&str, Box<dyn Read>) = match file {
        Some(p) => (p, Box::new(std::fs::File::open(p).map_err(|e| format!("{p}: {e}"))?)),
        None => ("stdin", Box::new(std::io::stdin())),
    };
    let mut buf = Vec::new();
    let cap = u64::try_from(limit.saturating_add(1)).unwrap_or(u64::MAX);
    reader.take(cap).read_to_end(&mut buf).map_err(|e| format!("{name}: {e}"))?;
    if buf.len() > limit {
        return Err(Failure { status: EXIT_TOO_LARGE, message: format!("input too large: more than {limit} bytes") });
    }
    String::from_utf8(buf).map_err(|_| Failure::from(format!("{name}: the input is not valid UTF-8")))
}

/// The redactor of `redact` and `messages`, from the options they share; the other arguments are returned.
fn redactor_from(base: &RedactorBuilder, args: &[String]) -> Result<(Redactor, Vec<String>), Failure> {
    let (mut b, args) = mode_from(args, base.clone())?;
    let (max_input, args) = take_number(&args, "--max-input-bytes")?;
    let (policy, args) = take_value(&args, "--on-limit")?;
    if let Some(n) = max_input {
        b = b.max_input_bytes(n);
    }
    if let Some(p) = policy {
        b = b.on_limit(limit_policy(&p)?);
    }
    let (b, args) = placeholders_from(&args, b)?;
    Ok((b.try_build()?, args))
}

fn redact(base: &RedactorBuilder, args: &[String]) -> Result<(), Failure> {
    let (as_json, args) = take_flag(args, "--json");
    let (outputs, args) = Outputs::from(&args)?;
    let (r, args) = redactor_from(base, &args)?;
    if as_json && outputs.split() {
        return Err("--json writes the original values: use --release-out and --mapping-out without it".into());
    }
    if as_json {
        outputs.check_originals(&r, "redact --json")?;
    }
    let text = read_input(args.first(), r.max_input_bytes())?;
    if outputs.split() {
        let mut mapping = Mapping::new();
        let release = r.redact_release_json(&text, &mut mapping)?;
        outputs.write_release(&[&release], &mapping)?;
        outputs.write_manifest(&r, &[&release])?;
        write_out(&json_field(&release, "text")?)?;
        return finished(&r, json_complete(&release)?);
    }
    if as_json {
        let json = r.redact_text_json(&text)?;
        outputs.write_manifest(&r, &[&json])?;
        let complete = json_complete(&json)?;
        write_out(&(json + "\n"))?;
        return finished(&r, complete);
    }
    let out = r.redact(&text)?;
    outputs.write_manifest_of(&r, &out)?;
    write_out(&out.text)?;
    finished(&r, out.complete)
}

fn messages(base: &RedactorBuilder, args: &[String]) -> Result<(), Failure> {
    let (no_cross, args) = take_flag(args, "--no-cross-message");
    let (outputs, args) = Outputs::from(&args)?;
    if outputs.split() {
        return Err("messages: --release-out and --mapping-out are for redact and json".into());
    }
    let (r, args) = redactor_from(&base.clone().cross_message(!no_cross), &args)?;
    outputs.check_originals(&r, "messages")?;
    let request = read_input(args.first(), r.max_input_bytes())?;
    let json = r.redact_messages_json(&request)?;
    outputs.write_manifest(&r, &[&json])?;
    let complete = json_complete(&json)?;
    write_out(&(json + "\n"))?;
    finished(&r, complete)
}

/// `json`: one JSON result per text, or with `--release-out` and `--mapping-out` one values-free release per text
/// and one mapping for all of them; and the run manifest of all of them with `--manifest-out`.
fn json_command(base: &RedactorBuilder, args: &[String]) -> Result<(), Failure> {
    let (outputs, args) = Outputs::from(args)?;
    let (b, args) = mode_from(&args, base.clone())?;
    let (b, args) = placeholders_from(&args, b)?;
    let r = b.try_build()?;
    let texts = read_texts(arg(&args, 0, "TEXTS.json")?)?;
    let results = if outputs.split() {
        let mut mapping = Mapping::new();
        let releases = texts.iter().map(|t| r.redact_release_json(t, &mut mapping)).collect::<Result<Vec<_>, _>>()?;
        outputs.write_release(&releases, &mapping)?;
        releases
    } else {
        outputs.check_originals(&r, "json")?;
        json(&r, &texts)?
    };
    Ok(outputs.write_manifest(&r, &results)?)
}

/// A string field of an engine JSON result.
fn json_field(json: &str, field: &str) -> Result<String, Failure> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| Failure::from(e.to_string()))?;
    v[field].as_str().map(str::to_owned).ok_or_else(|| Failure::from(format!("the engine result has no {field:?}")))
}

/// The `"complete"` flag of an engine JSON result.
fn json_complete(json: &str) -> Result<bool, Failure> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| Failure::from(e.to_string()))?;
    v["complete"].as_bool().ok_or_else(|| Failure::from("the engine result has no \"complete\" flag"))
}

/// Success, or `EXIT_INCOMPLETE` (after the output is written) when a scan stopped early.
fn finished(r: &Redactor, complete: bool) -> Result<(), Failure> {
    if complete {
        return Ok(());
    }
    let what = match r.on_limit() {
        openanonymizer_core::LimitPolicy::Report => "the output may miss values",
        _ => "the text it could not finish is masked",
    };
    Err(Failure { status: EXIT_INCOMPLETE, message: format!("incomplete scan: a rule reached its step limit; {what}") })
}

fn write_out(out: &str) -> Result<(), Failure> {
    std::io::stdout().write_all(out.as_bytes()).map_err(|e| Failure::from(e.to_string()))
}

/// The texts of a JSON list of strings in the file at `path`.
fn read_texts(path: &str) -> Result<Vec<String>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("{path}: {e}"))
}

/// One `redact_text_json` line per text (the expected output of the bindings smoke test); the lines are also
/// returned.
fn json(r: &Redactor, texts: &[String]) -> Result<Vec<String>, String> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut results = Vec::with_capacity(texts.len());
    for t in texts {
        let result = r.redact_text_json(t).map_err(|e| e.to_string())?;
        writeln!(out, "{result}").map_err(|e| e.to_string())?;
        results.push(result);
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(results)
}

/// The analysis of a corpus by `r`, one JSON line per text in the format of a golden span file.
fn dump(paths: &[PathBuf], out: &str, r: &Redactor) -> Result<(), String> {
    let texts = corpus::load(paths)?;
    let refs: Vec<&str> = texts.iter().map(|t| t.2.as_str()).collect();
    let t0 = std::time::Instant::now();
    let res = r.analyze_batch(&refs);
    eprintln!("{} texts in {:.2}s (batch, all cores)", texts.len(), t0.elapsed().as_secs_f64());
    let file = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut fh = std::io::BufWriter::new(file);
    for ((s, i, _), found) in texts.iter().zip(res) {
        let found = found.map_err(|e| format!("{s} #{i}: {e}"))?;
        let spans: Vec<serde_json::Value> =
            found.matches.iter().map(|m| serde_json::json!([m.start, m.end, m.kind, m.value, m.reason])).collect();
        writeln!(fh, "{}", serde_json::json!({"set": s, "i": i, "spans": spans})).map_err(|e| e.to_string())?;
    }
    fh.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn input_over_the_limit_is_refused_without_reading_it_all() {
        let path = std::env::temp_dir().join(format!("openanonymizer-cli-{}.txt", std::process::id()));
        std::fs::write(&path, "DNI 48213067F").unwrap();
        let p = path.to_string_lossy().into_owned();
        assert_eq!(read_input(Some(&p), 13).ok(), Some("DNI 48213067F".to_owned()));
        let err = read_input(Some(&p), 12).err().unwrap();
        assert_eq!((err.status, err.message.as_str()), (EXIT_TOO_LARGE, "input too large: more than 12 bytes"));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_limit_policy_is_named_on_the_command_line() {
        use openanonymizer_core::LimitPolicy;
        let (r, rest) = redactor_from(&Redactor::builder(), &args(&["--on-limit", "refuse", "f.txt"])).unwrap();
        assert_eq!((r.on_limit(), rest), (LimitPolicy::Refuse, args(&["f.txt"])));
        assert_eq!(
            redactor_from(&Redactor::builder(), &args(&["--on-limit=report"])).unwrap().0.on_limit(),
            LimitPolicy::Report
        );
        assert_eq!(redactor_from(&Redactor::builder(), &args(&[])).unwrap().0.on_limit(), LimitPolicy::Mask);
        assert!(redactor_from(&Redactor::builder(), &args(&["--on-limit", "ignore"])).is_err());
        assert!(redactor_from(&Redactor::builder(), &args(&["--on-limit"])).is_err());
    }

    #[test]
    fn a_placeholder_key_comes_from_a_file() {
        let path = std::env::temp_dir().join(format!("openanonymizer-cli-key-{}", std::process::id()));
        std::fs::write(&path, b"a synthetic key\n").unwrap();
        let p = path.to_string_lossy().into_owned();
        let (r, rest) = redactor_from(
            &Redactor::builder(),
            &args(&["--placeholder-key-file", &p, "--placeholder-length=9", "f.txt"]),
        )
        .unwrap();
        assert_eq!((r.keyed_placeholders(), r.placeholder_length(), rest), (true, 9, args(&["f.txt"])));
        let keyed = r.redact("DNI 48213067F").unwrap().text;
        let same = Redactor::builder().placeholder_key(b"a synthetic key\n").placeholder_length(9);
        assert_eq!(keyed, same.build().redact("DNI 48213067F").unwrap().text, "every byte of the file is the key");
        assert!(redactor_from(
            &Redactor::builder(),
            &args(&["--placeholder-key-file", &p, "--placeholder-length", "7"])
        )
        .is_err());
        assert!(redactor_from(
            &Redactor::builder(),
            &args(&["--placeholder-key-file", &p, "--placeholder-length", "17"])
        )
        .is_err());
        std::fs::write(&path, b"").unwrap();
        let empty = redactor_from(&Redactor::builder(), &args(&["--placeholder-key-file", &p])).err().unwrap();
        assert!(empty.message.ends_with("the file is empty"), "{}", empty.message);
        std::fs::remove_file(&path).unwrap();
        assert!(redactor_from(&Redactor::builder(), &args(&["--placeholder-key-file", &p])).is_err(), "a missing file");
        assert!(!redactor_from(&Redactor::builder(), &args(&[])).unwrap().0.keyed_placeholders());
    }

    #[test]
    fn a_release_id_scopes_the_key() {
        let path = std::env::temp_dir().join(format!("openanonymizer-cli-scope-{}", std::process::id()));
        std::fs::write(&path, b"a synthetic surrogate key").unwrap();
        let p = path.to_string_lossy().into_owned();
        let build = |extra: &[&str]| {
            let mut a = vec!["--placeholder-key-file", p.as_str(), "--replace", "surrogate"];
            a.extend_from_slice(extra);
            redactor_from(&Redactor::builder(), &args(&a)).map(|(r, _)| r)
        };
        let scoped = build(&["--release-id", "2026-q4", "--recipient", "clinic"]).unwrap();
        assert!(scoped.key_scoped());
        let text = "+34 612 345 678";
        let other = build(&["--release-id", "2027-q1", "--recipient", "clinic"]).unwrap();
        assert_ne!(scoped.redact(text).unwrap().text, other.redact(text).unwrap().text);
        assert!(!build(&[]).unwrap().key_scoped());
        assert!(build(&["--recipient", "clinic"]).is_err(), "a recipient needs a release id");
        assert!(redactor_from(&Redactor::builder(), &args(&["--release-id", "r"])).is_err(), "and a key");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_replacement_is_named_on_the_command_line() {
        use openanonymizer_core::{Replace, SurrogateProfile};
        let (r, rest) =
            redactor_from(&Redactor::builder(), &args(&["--replace", "surrogate", "--surrogate-profile=valid", "f"]))
                .unwrap();
        assert_eq!(
            (r.replace(), r.surrogate_profile(), rest),
            (Replace::Surrogate, SurrogateProfile::Valid, args(&["f"]))
        );
        assert_eq!(redactor_from(&Redactor::builder(), &args(&[])).unwrap().0.replace(), Replace::Placeholder);
        assert!(redactor_from(&Redactor::builder(), &args(&["--replace", "fake"])).is_err());
        assert!(redactor_from(&Redactor::builder(), &args(&["--surrogate-profile", "loose"])).is_err());
        for (former, now) in [("strict", "invalid"), ("utility", "valid")] {
            let renamed = redactor_from(&Redactor::builder(), &args(&["--surrogate-profile", former])).unwrap_err();
            assert_eq!(renamed.status, EXIT_USAGE);
            assert!(renamed.message.contains(&format!("renamed to '{now}'")), "{}", renamed.message);
        }
        let keyed = redactor_from(&Redactor::builder(), &args(&["--replace", "keyed"])).unwrap_err();
        assert_eq!(keyed.status, EXIT_USAGE, "keyed placeholders need a key file");
    }

    #[test]
    fn the_mode_options_build_the_judge_modes() {
        use openanonymizer_core::Mode;
        let (r, rest) = redactor_from(&Redactor::builder(), &args(&["--mode", "fast", "f.txt"])).unwrap();
        assert_eq!((r.mode(), r.strict(), rest), (Mode::Fast, false, args(&["f.txt"])));
        assert!(
            redactor_from(&Redactor::builder(), &args(&["--strict"])).unwrap().0.strict(),
            "the strict rule switches alone"
        );
        let bad = redactor_from(&Redactor::builder(), &args(&["--mode", "quick"])).unwrap_err();
        assert_eq!(bad.status, EXIT_USAGE);
        let missing =
            redactor_from(&Redactor::builder(), &args(&["--mode=full", "--judge-model", "/nonexistent/judge"]))
                .unwrap_err();
        assert_eq!(missing.status, EXIT_JUDGE, "{}", missing.message);
        for (former, now) in [("precise", "fast"), ("strict", "full"), ("balanced", "full")] {
            let renamed = redactor_from(&Redactor::builder(), &args(&["--mode", former])).unwrap_err();
            assert_eq!(renamed.status, EXIT_USAGE);
            assert!(renamed.message.contains(&format!("renamed to '{now}'")), "{}", renamed.message);
        }
        assert!(redactor_from(&Redactor::builder(), &args(&["--mode", "full", "--judge-threads", "0"])).is_err());
    }

    #[test]
    fn an_incomplete_scan_exits_with_its_own_status() {
        let r = Redactor::new();
        assert!(finished(&r, true).is_ok());
        let f = finished(&r, false).err().unwrap();
        assert_eq!(f.status, EXIT_INCOMPLETE);
        assert!(f.message.ends_with("masked"), "{}", f.message);
        assert_eq!(json_complete(r#"{"text":"","matches":[],"complete":false}"#).ok(), Some(false));
    }

    #[test]
    fn engine_errors_have_their_exit_status() {
        assert_eq!(Failure::from(openanonymizer_core::Error::Incomplete).status, EXIT_INCOMPLETE);
        let too_large = openanonymizer_core::Error::InputTooLarge { len: 9, limit: 8 };
        assert_eq!(Failure::from(too_large).status, EXIT_TOO_LARGE);
        let bad = openanonymizer_core::Error::Request { message: "x".into() };
        assert_eq!(Failure::from(bad).status, EXIT_USAGE);
    }
}
