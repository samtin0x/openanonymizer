//! The judge model of OpenAnonymizer's Full mode.
//!
//! A [`Classifier`] is a binary text classifier (XLM-RoBERTa base fine-tuned on the judge's inputs, quantised to
//! int8) run with ONNX Runtime on the CPU, and in a schema 2 model also a token tagger of people's names and
//! organisations on the same network ([`Classifier::tag`]). It reads a model directory that holds:
//!
//! - [`TOKENIZER_FILE`] (`tokenizer.json`), the Hugging Face tokenizer;
//! - [`MODEL_FILE`] (`model_int8.onnx`), the network, with the inputs `input_ids` and (optionally in schema 1)
//!   `attention_mask`, and a judge output of two logits per input (not personal, personal): `judge_logits`, else
//!   the first output. A schema 2 network may also take [`TASK_INPUT`] (`task`), an int64 scalar that picks the
//!   path a call runs: 0 the judge's, 1 the tagger's. The engine feeds it whenever the network has it, so a call
//!   skips the layers only the other output needs;
//! - optionally [`CONFIG_FILE`] (`config.json`), whose `openanonymizer` block names the outputs and describes the
//!   tagger ([`config`]). Without the block the model is schema 1: the judge alone.
//!
//! [`Classifier::open`] only checks that the files exist; the tokenizer and the ONNX session load on first use
//! (or on [`Classifier::load`]), once per classifier. The weights are not part of this crate: [`judge_dir`] finds
//! the published model ([`published`]) in a local cache, or downloads it from Hugging Face into the cache, checking
//! the SHA-256 and size of every file first ([`download`]).
//!
//! ONNX Runtime is not linked in: Microsoft's official library (1.17 or newer; `libonnxruntime.so`,
//! `libonnxruntime.dylib` or `onnxruntime.dll`) is loaded on first use, once per process, from
//! [`Options::runtime`], else the path in `ORT_DYLIB_PATH`, else the model directory, else the system's library
//! search path. Use the official release: other builds of ONNX Runtime can give this int8 model different
//! probabilities (the prebuilt static libraries of the `ort` project, up to 0.45 apart).
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod config;
pub mod download;
pub mod published;
pub mod tagger;

pub use config::{ModelConfig, TaggerConfig, CONFIG_FILE};
pub use download::{cache_root, cached, fetch, judge_dir, ModelFile, Release, Source};
pub use tagger::{Tagged, TaggedToken};

use ort::session::builder::GraphOptimizationLevel;
use ort::session::{OutputSelector, RunOptions, Session};
use ort::value::Tensor;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokenizers::utils::padding::{pad_encodings, PaddingParams};
use tokenizers::utils::truncation::{truncate_encodings, TruncationParams};
use tokenizers::{Encoding, PostProcessor, Tokenizer};

/// The tokenizer file of a model directory.
pub const TOKENIZER_FILE: &str = "tokenizer.json";
/// The ONNX file of a model directory.
pub const MODEL_FILE: &str = "model_int8.onnx";
/// The longest input the classifier reads, in tokens (special tokens included); longer inputs are truncated.
pub const MAX_TOKENS: usize = 128;
/// The default number of intra-op threads of the ONNX session: the available cores, at most 8.
pub const MAX_DEFAULT_THREADS: usize = 8;
/// The environment variable that names the ONNX Runtime library.
pub const RUNTIME_ENV: &str = "ORT_DYLIB_PATH";
/// The optional input of a schema 2 network that picks the path a call runs, an int64 scalar: 0 for the judge
/// (`judge_logits`), 1 for the tagger (`token_logits`). A network without it runs every node on every call.
pub const TASK_INPUT: &str = "task";

/// The path of a schema 2 network a call runs, fed as [`TASK_INPUT`] when the network has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    /// The judge: `judge_logits` (0).
    Judge = 0,
    /// The tagger: `token_logits` (1).
    Tagger = 1,
}

/// The padding token of the tokenizer.
const PAD_TOKEN: &str = "<pad>";
/// The id of [`PAD_TOKEN`] when the vocabulary has none (XLM-R's).
const PAD_ID_FALLBACK: u32 = 1;

/// What went wrong with the judge model.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelError {
    /// The model directory, or one of its files, does not exist.
    Missing {
        /// The path that is missing.
        path: PathBuf,
    },
    /// The tokenizer or the ONNX model failed to load.
    Load {
        /// What failed.
        message: String,
    },
    /// The model failed on an input batch, or returned an output of an unexpected shape.
    Inference {
        /// What failed.
        message: String,
    },
    /// The published model could not be downloaded or stored in the cache.
    Download {
        /// What failed (with the URL or the path; never a token).
        message: String,
    },
    /// A downloaded file has another size or SHA-256 than the published model says; it was deleted.
    Checksum {
        /// The file name.
        file: String,
        /// What differs.
        message: String,
    },
    /// The cache does not hold the published model and downloading is off ([`download::OFFLINE_ENV`] or
    /// [`download::HF_OFFLINE_ENV`]).
    Offline {
        /// The cache directory the model was looked for in.
        dir: PathBuf,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::Missing { path } => write!(f, "judge model: {} does not exist", path.display()),
            ModelError::Load { message } => write!(f, "judge model failed to load: {message}"),
            ModelError::Inference { message } => write!(f, "judge model failed to score: {message}"),
            ModelError::Download { message } => write!(f, "model download failed: {message}"),
            ModelError::Checksum { file, message } => write!(
                f,
                "model download failed: {file} does not match the published model ({message}); the file was \
                 deleted"
            ),
            ModelError::Offline { dir } => write!(
                f,
                "the model is not in the cache ({}) and downloading is off ({} or {}): give the model \
                 directory (judge_model or OPENANONYMIZER_JUDGE_DIR), or download it beforehand (`openanonymizer \
                 model download`)",
                dir.display(),
                download::OFFLINE_ENV,
                download::HF_OFFLINE_ENV
            ),
        }
    }
}

impl std::error::Error for ModelError {}

/// How a [`Classifier`] runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Intra-op threads of the ONNX session (at least 1).
    pub threads: usize,
    /// The ONNX Runtime library to load. None: the path in [`RUNTIME_ENV`], else the library in the model
    /// directory, else the platform's library name on the system's search path. The first classifier that loads
    /// picks the library for the whole process (see [`Classifier::load`]).
    pub runtime: Option<PathBuf>,
}

impl Default for Options {
    /// [`default_threads`] intra-op threads, the runtime library found as [`Options::runtime`] says.
    fn default() -> Options {
        Options { threads: default_threads(), runtime: None }
    }
}

/// The file name of the ONNX Runtime library on this platform: `libonnxruntime.so`, `libonnxruntime.dylib` or
/// `onnxruntime.dll`.
#[must_use]
pub fn runtime_library_name() -> String {
    format!("{}onnxruntime{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

/// The available cores, at most [`MAX_DEFAULT_THREADS`].
#[must_use]
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from).min(MAX_DEFAULT_THREADS)
}

/// The judge classifier of one model directory. `Send + Sync`: share one between threads; inference calls are
/// serialised on its single ONNX session, which runs each batch on [`Options::threads`] threads.
pub struct Classifier {
    dir: PathBuf,
    options: Options,
    config: ModelConfig,
    loaded: OnceLock<Result<Loaded, ModelError>>,
}

/// The tokenizer and the session, once loaded.
struct Loaded {
    /// The tokenizer, without truncation or padding: the judge truncates its inputs ([`Loaded::encode`]), the
    /// tagger cuts a text into windows.
    tokenizer: Tokenizer,
    /// The truncation of a judge input: [`MAX_TOKENS`] less the special tokens the tokenizer adds.
    truncation: TruncationParams,
    padding: PaddingParams,
    session: Mutex<Session>,
    /// Whether the network takes an `attention_mask` input.
    takes_mask: bool,
    /// Whether the network takes a [`TASK_INPUT`].
    takes_task: bool,
    /// The name of the judge output.
    judge_output: String,
    /// The tagger of a schema 2 model.
    tagging: Option<Tagging>,
}

/// What the tagging call needs besides the session and the tokenizer.
struct Tagging {
    config: TaggerConfig,
    /// The id of the lone word-start token ([`tagger::SPACE_TOKEN`]).
    space: Option<u32>,
}

impl fmt::Debug for Classifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Classifier")
            .field("dir", &self.dir)
            .field("options", &self.options)
            .field("schema", &self.config.schema)
            .field("loaded", &matches!(self.loaded.get(), Some(Ok(_))))
            .finish()
    }
}

impl Classifier {
    /// The classifier of the model directory `dir`, with the default [`Options`]. Nothing is loaded yet.
    ///
    /// # Errors
    /// [`ModelError::Missing`] when `dir`, its [`TOKENIZER_FILE`] or its [`MODEL_FILE`] does not exist;
    /// [`ModelError::Load`] when its [`CONFIG_FILE`] is malformed or needs a newer engine.
    pub fn open(dir: impl AsRef<Path>) -> Result<Classifier, ModelError> {
        Classifier::with_options(dir, Options::default())
    }

    /// The classifier of the model directory `dir`, with `options` (a thread count of 0 counts as 1).
    ///
    /// # Errors
    /// As [`Classifier::open`].
    pub fn with_options(dir: impl AsRef<Path>, options: Options) -> Result<Classifier, ModelError> {
        let dir = dir.as_ref().to_path_buf();
        for path in [dir.clone(), dir.join(TOKENIZER_FILE), dir.join(MODEL_FILE)] {
            if !path.exists() {
                return Err(ModelError::Missing { path });
            }
        }
        let config = ModelConfig::read(&dir)?;
        let options = Options { threads: options.threads.max(1), ..options };
        Ok(Classifier { dir, options, config, loaded: OnceLock::new() })
    }

    /// The model directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The options the classifier runs with.
    #[must_use]
    pub fn options(&self) -> &Options {
        &self.options
    }

    /// What the model directory's [`CONFIG_FILE`] says about the network.
    #[must_use]
    pub fn config(&self) -> &ModelConfig {
        &self.config
    }

    /// Whether the network has a tagger: a schema 2 model with a `tagger` block. Its output is checked when the
    /// model loads, which fails without it.
    #[must_use]
    pub fn has_tagger(&self) -> bool {
        self.config.schema >= 2 && self.config.tagger.is_some()
    }

    /// Load the tokenizer and the ONNX session now instead of on first use. A failed load is kept: later calls
    /// return the same error. ONNX Runtime allows one library per process: the first classifier to load picks it,
    /// and later classifiers share it whatever their [`Options::runtime`].
    ///
    /// # Errors
    /// [`ModelError::Load`] when the tokenizer or the model cannot be loaded, or the network lacks an output or an
    /// input its configuration needs.
    pub fn load(&self) -> Result<(), ModelError> {
        self.loaded().map(|_| ())
    }

    /// P(personal) of every input, in order, scored as one padded batch. An empty batch loads nothing.
    ///
    /// # Errors
    /// [`ModelError::Load`] when the model cannot be loaded, [`ModelError::Inference`] when it fails on the batch.
    pub fn probabilities(&self, inputs: &[String]) -> Result<Vec<f32>, ModelError> {
        if inputs.is_empty() {
            return Ok(vec![]);
        }
        let loaded = self.loaded()?;
        let encodings = loaded.encode(inputs)?;
        let logits = loaded.judge(&encodings)?;
        Ok(logits.as_chunks::<2>().0.iter().map(|&[n, p]| positive_probability(n, p)).collect())
    }

    /// The tagger's probabilities for every token of `text`, as the [`tagger`] module describes: per head of the
    /// configuration, P(O), P(B) and P(I). Offsets are code points of `text`. A text without tokens runs nothing.
    ///
    /// # Errors
    /// [`ModelError::Load`] when the model cannot be loaded, [`ModelError::Inference`] when it has no tagger
    /// ([`has_tagger`](Classifier::has_tagger)) or fails on a batch.
    pub fn tag(&self, text: &str) -> Result<Tagged, ModelError> {
        let loaded = self.loaded()?;
        let tagging = loaded.tagging.as_ref().ok_or_else(|| ModelError::Inference {
            message: "the model has no tagger (it needs schema 2 with a \"tagger\" block in config.json)".to_owned(),
        })?;
        loaded.tag(tagging, text)
    }

    fn loaded(&self) -> Result<&Loaded, ModelError> {
        self.loaded.get_or_init(|| Loaded::new(&self.dir, &self.options, &self.config)).as_ref().map_err(Clone::clone)
    }
}

impl Loaded {
    fn new(dir: &Path, options: &Options, config: &ModelConfig) -> Result<Loaded, ModelError> {
        let load = |e: &dyn fmt::Display| ModelError::Load { message: e.to_string() };
        let mut tokenizer = Tokenizer::from_file(dir.join(TOKENIZER_FILE)).map_err(|e| load(&*e))?;
        tokenizer.with_padding(None);
        tokenizer.with_truncation(None).map_err(|e| load(&*e))?;
        let added = tokenizer.get_post_processor().map_or(0, |p| p.added_tokens(false));
        let truncation =
            TruncationParams { max_length: MAX_TOKENS.saturating_sub(added), ..TruncationParams::default() };
        let pad_id = tokenizer.token_to_id(PAD_TOKEN).filter(|&id| id != 0).unwrap_or(PAD_ID_FALLBACK);
        let padding = PaddingParams { pad_id, pad_token: PAD_TOKEN.to_owned(), ..PaddingParams::default() };
        let runtime = runtime_library(options.runtime.as_deref(), std::env::var_os(RUNTIME_ENV), dir);
        let session = session(&dir.join(MODEL_FILE), options.threads, &runtime).map_err(|e| load(&e))?;
        let takes_mask = session.inputs().iter().any(|i| i.name() == "attention_mask");
        let takes_task = session.inputs().iter().any(|i| i.name() == TASK_INPUT);
        let judge_output = judge_output(&session, config).map_err(|e| load(&e))?;
        let tagging = match &config.tagger {
            Some(tagger) => {
                check_tagger(&session, tagger, takes_mask).map_err(|e| load(&e))?;
                let space = tokenizer.token_to_id(tagger::SPACE_TOKEN);
                Some(Tagging { config: tagger.clone(), space })
            }
            None => None,
        };
        let session = Mutex::new(session);
        Ok(Loaded { tokenizer, truncation, padding, session, takes_mask, takes_task, judge_output, tagging })
    }

    /// The inputs tokenized (truncated to [`MAX_TOKENS`]) and padded to the longest of the batch. Each is what the
    /// tokenizer gives with truncation at [`MAX_TOKENS`]: the tokens, cut to leave room for `<s>` and `</s>`,
    /// then the special tokens.
    fn encode(&self, inputs: &[String]) -> Result<Vec<Encoding>, ModelError> {
        let inference = |e: &dyn fmt::Display| ModelError::Inference { message: e.to_string() };
        let encode = |s: &str| -> tokenizers::Result<Encoding> {
            let (tokens, _) = truncate_encodings(self.tokenizer.encode(s, false)?, None, &self.truncation)?;
            self.tokenizer.post_process(tokens, None, true)
        };
        let mut encodings =
            inputs.iter().map(|s| encode(s.as_str()).map_err(|e| inference(&*e))).collect::<Result<Vec<_>, _>>()?;
        pad_encodings(&mut encodings, &self.padding).map_err(|e| inference(&*e))?;
        Ok(encodings)
    }

    /// The judge logits of the batch, two per input.
    fn judge(&self, encodings: &[Encoding]) -> Result<Vec<f32>, ModelError> {
        let width = encodings.first().map_or(0, Encoding::len);
        let column = |f: fn(&Encoding) -> &[u32]| -> Vec<i64> {
            encodings.iter().flat_map(|e| f(e).iter().map(|&x| i64::from(x))).collect()
        };
        let mask = self.takes_mask.then(|| column(Encoding::get_attention_mask));
        let (dims, logits) =
            self.run([encodings.len(), width], column(Encoding::get_ids), mask, &self.judge_output, Task::Judge)?;
        let expected = [i64::try_from(encodings.len()).unwrap_or(i64::MAX), 2];
        if dims[..] != expected {
            return Err(ModelError::Inference {
                message: format!("expected logits of shape {expected:?}, got {dims:?}"),
            });
        }
        Ok(logits)
    }

    /// Run the network on a batch of `shape` (inputs, tokens) and return the dimensions and values of `output`.
    /// Only `output` is asked for, so it alone is copied out. ONNX Runtime runs every node of the graph whatever
    /// the outputs asked for, so a network whose judge and tagger share one graph runs both paths on every call
    /// unless it branches on [`TASK_INPUT`], which is then set to `task`.
    fn run(
        &self,
        shape: [usize; 2],
        ids: Vec<i64>,
        mask: Option<Vec<i64>>,
        output: &str,
        task: Task,
    ) -> Result<(Vec<i64>, Vec<f32>), ModelError> {
        let inference = |e: &dyn fmt::Display| ModelError::Inference { message: e.to_string() };
        let ids = Tensor::from_array((shape, ids)).map_err(|e| inference(&e))?;
        let mut feeds = ort::inputs! { "input_ids" => ids };
        if let Some(mask) = mask {
            let mask = Tensor::from_array((shape, mask)).map_err(|e| inference(&e))?;
            feeds.push(("attention_mask".into(), mask.into()));
        }
        if self.takes_task {
            let task = Tensor::from_array(((), vec![task as i64])).map_err(|e| inference(&e))?;
            feeds.push((TASK_INPUT.into(), task.into()));
        }
        let options =
            RunOptions::new().map_err(|e| inference(&e))?.with_outputs(OutputSelector::no_default().with(output));
        let mut session = self.session.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let outputs = session.run_with_options(feeds, &options).map_err(|e| inference(&e))?;
        let value = outputs
            .get(output)
            .ok_or_else(|| ModelError::Inference { message: format!("the network has no output {output:?}") })?;
        let (dims, values) = value.try_extract_tensor::<f32>().map_err(|e| inference(&e))?;
        Ok((dims.to_vec(), values.to_vec()))
    }

    /// The tagger's probabilities for the tokens of `text`.
    fn tag(&self, tagging: &Tagging, text: &str) -> Result<Tagged, ModelError> {
        let inference = |m: String| ModelError::Inference { message: m };
        let enc = self.tokenizer.encode_char_offsets(text, true).map_err(|e| inference(e.to_string()))?;
        let (ids, offsets, special) = (enc.get_ids(), enc.get_offsets(), enc.get_special_tokens_mask());
        let n = ids.len();
        if n < 2 || special[0] == 0 || special[n - 1] == 0 {
            return Err(inference("the tokenizer does not frame a text with <s> and </s>".to_owned()));
        }
        let cfg = &tagging.config;
        let (windows, complete) = tagger::plan(n - 2, cfg.window_body(), cfg.stride_tokens, cfg.max_windows);
        let width = cfg.width();
        let mut rows: Vec<Vec<f32>> = Vec::with_capacity(windows.len());
        for batch in windows.chunks(cfg.batch_windows) {
            let len = batch.iter().map(|w| w.len() + 2).max().unwrap_or(2);
            let mut input = Vec::with_capacity(batch.len() * len);
            let mut mask = Vec::with_capacity(batch.len() * len);
            for w in batch {
                let body = &ids[1..n - 1];
                input.push(i64::from(ids[0]));
                input.extend(body[w.clone()].iter().map(|&x| i64::from(x)));
                input.push(i64::from(ids[n - 1]));
                input.resize(input.len() + len - w.len() - 2, i64::from(self.padding.pad_id));
                mask.resize(mask.len() + w.len() + 2, 1);
                mask.resize(mask.len() + len - w.len() - 2, 0);
            }
            let (dims, logits) = self.run([batch.len(), len], input, Some(mask), &cfg.output, Task::Tagger)?;
            let expected = [batch.len(), len, width].map(|d| i64::try_from(d).unwrap_or(i64::MAX));
            if dims[..] != expected {
                return Err(inference(format!("expected token logits of shape {expected:?}, got {dims:?}")));
            }
            for (r, w) in batch.iter().enumerate() {
                let first = (r * len + 1) * width;
                rows.push(logits[first..first + w.len() * width].to_vec());
            }
        }
        let mut tokens = vec![];
        for (i, k) in tagger::owners(&windows).into_iter().enumerate() {
            let j = i + 1;
            let (start, end) = offsets[j];
            if special[j] != 0 || start == end || Some(ids[j]) == tagging.space {
                continue;
            }
            let at = (i - windows[k].start) * width;
            let probs = rows[k][at..at + width].as_chunks::<3>().0.iter().map(|&l| tagger::softmax3(l)).collect();
            tokens.push(TaggedToken { id: ids[j], start, end, probs });
        }
        Ok(Tagged { tokens, windows: windows.len(), complete })
    }
}

/// The judge output of the session: the one the configuration names, else [`config::JUDGE_OUTPUT`] when the
/// session has it, else the first output.
fn judge_output(session: &Session, config: &ModelConfig) -> Result<String, String> {
    let outputs = session.outputs();
    let has = |name: &str| outputs.iter().any(|o| o.name() == name);
    match &config.judge_output {
        Some(name) if has(name) => Ok(name.clone()),
        Some(name) => Err(format!("the network has no judge output {name:?}")),
        None if has(config::JUDGE_OUTPUT) => Ok(config::JUDGE_OUTPUT.to_owned()),
        None => outputs.first().map(|o| o.name().to_owned()).ok_or_else(|| "the network has no output".to_owned()),
    }
}

/// Whether the session has what the tagger needs: an `attention_mask` input, and the token output with three
/// logits per head on its last axis (when the axis is fixed; it is checked on every batch too).
fn check_tagger(session: &Session, tagger: &TaggerConfig, takes_mask: bool) -> Result<(), String> {
    if !takes_mask {
        return Err("a schema 2 network needs an attention_mask input".to_owned());
    }
    let output = session
        .outputs()
        .iter()
        .find(|o| o.name() == tagger.output)
        .ok_or_else(|| format!("the network has no tagger output {:?}", tagger.output))?;
    let last = output.dtype().tensor_shape().and_then(|s| s.last().copied());
    match last {
        Some(d) if d >= 0 && usize::try_from(d).ok() != Some(tagger.width()) => Err(format!(
            "the tagger output {:?} has {d} logits per token, not 3 per head of {:?}",
            tagger.output, tagger.heads
        )),
        _ => Ok(()),
    }
}

/// The CPU session of the ONNX file at `path`: every graph optimisation, `threads` intra-op threads, sequential
/// execution.
fn session(path: &Path, threads: usize, runtime: &Path) -> Result<Session, String> {
    session_with(path, threads, environment(runtime)?).map_err(|e| e.to_string())
}

fn session_with(path: &Path, threads: usize, env: &ort::environment::Environment) -> ort::Result<Session> {
    Session::builder(env)?
        .with_optimization_level(GraphOptimizationLevel::All)?
        .with_intra_threads(threads)?
        .with_inter_threads(1)?
        .commit_from_file(path)
}

/// The ONNX Runtime library to load: `explicit` ([`Options::runtime`]), else `env` (the value of [`RUNTIME_ENV`])
/// when it is not empty, else the library in the model directory `dir`, else the platform's library name, found on
/// the system's search path.
fn runtime_library(explicit: Option<&Path>, env: Option<std::ffi::OsString>, dir: &Path) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Some(path) = env.filter(|v| !v.is_empty()) {
        return PathBuf::from(path);
    }
    let name = runtime_library_name();
    let local = dir.join(&name);
    if local.exists() {
        local
    } else {
        PathBuf::from(name)
    }
}

/// The process's ONNX Runtime environment, from the library at `runtime`, created on first use: ONNX Runtime
/// allows one library and one environment per process, so a later classifier shares them whatever its `runtime`.
fn environment(runtime: &Path) -> Result<&'static ort::environment::Environment, String> {
    static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        let builder = ort::init_from(runtime).map_err(|e| {
            format!(
                "no ONNX Runtime library at {}: {e} (install Microsoft's official ONNX Runtime and set {RUNTIME_ENV} \
                 to its library, or put the library in the model directory)",
                runtime.display()
            )
        })?;
        builder.with_name("openanonymizer").with_telemetry(false).build().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(Clone::clone)
}

/// The softmax probability of the second class of a pair of logits, computed in single precision.
fn positive_probability(negative: f32, positive: f32) -> f32 {
    let top = negative.max(positive);
    let (n, p) = ((negative - top).exp(), (positive - top).exp());
    p / (n + p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_positive_probability_is_a_softmax() {
        assert!((positive_probability(0.0, 0.0) - 0.5).abs() < 1e-7);
        let p = positive_probability(-1.25, 2.5);
        let want = 2.5f64.exp() / (2.5f64.exp() + (-1.25f64).exp());
        assert!((f64::from(p) - want).abs() < 1e-6, "{p} vs {want}");
        assert!(positive_probability(1000.0, -1000.0).abs() < 1e-30, "no overflow");
        assert!((positive_probability(-1000.0, 1000.0) - 1.0).abs() < 1e-7, "no overflow");
    }

    #[test]
    fn a_missing_directory_or_file_is_reported() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-model-test-{}", std::process::id()));
        let err = Classifier::open(&dir).unwrap_err();
        assert_eq!(err, ModelError::Missing { path: dir.clone() });
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Classifier::open(&dir).unwrap_err(), ModelError::Missing { path: dir.join(TOKENIZER_FILE) });
        std::fs::write(dir.join(TOKENIZER_FILE), "{}").unwrap();
        assert_eq!(Classifier::open(&dir).unwrap_err(), ModelError::Missing { path: dir.join(MODEL_FILE) });
        std::fs::write(dir.join(MODEL_FILE), "not a model").unwrap();
        let c = Classifier::with_options(&dir, Options { threads: 0, runtime: None }).unwrap();
        assert_eq!(c.options().threads, 1, "at least one thread");
        assert_eq!(c.probabilities(&[]), Ok(vec![]), "an empty batch loads nothing");
        let err = c.load().unwrap_err();
        assert!(matches!(err, ModelError::Load { .. }), "{err}");
        assert_eq!(c.load().unwrap_err(), err, "a failed load is kept");
        assert!(c.probabilities(&["x".to_owned()]).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_runtime_library_is_the_option_then_the_variable_then_the_model_directory() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-runtime-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = runtime_library_name();
        let explicit = Path::new("/opt/ort/libonnxruntime.so.1.32.0");
        let env = || Some(std::ffi::OsString::from("/env/libonnxruntime"));
        assert_eq!(runtime_library(Some(explicit), env(), &dir), explicit, "the option first");
        assert_eq!(runtime_library(None, env(), &dir), Path::new("/env/libonnxruntime"), "then the variable");
        assert_eq!(runtime_library(None, Some("".into()), &dir), Path::new(&name), "an empty variable is unset");
        assert_eq!(runtime_library(None, None, &dir), Path::new(&name), "the search path without a local library");
        std::fs::write(dir.join(&name), "").unwrap();
        assert_eq!(runtime_library(None, None, &dir), dir.join(&name), "then the model directory");
        assert_eq!(runtime_library(None, env(), &dir), Path::new("/env/libonnxruntime"), "the variable before it");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_runtime_option_is_kept() {
        let dir = std::env::temp_dir().join(format!("openanonymizer-runtime-option-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(TOKENIZER_FILE), "{}").unwrap();
        std::fs::write(dir.join(MODEL_FILE), "").unwrap();
        let options = Options { threads: 2, runtime: Some(PathBuf::from("/opt/ort/onnxruntime.dll")) };
        let c = Classifier::with_options(&dir, options.clone()).unwrap();
        assert_eq!(c.options(), &options);
        assert_eq!(Options::default().runtime, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_runtime_library_name_is_the_platform_s() {
        let name = runtime_library_name();
        assert!(["libonnxruntime.so", "libonnxruntime.dylib", "onnxruntime.dll"].contains(&name.as_str()), "{name}");
    }

    #[test]
    fn the_default_thread_count_is_bounded() {
        let n = default_threads();
        assert!((1..=MAX_DEFAULT_THREADS).contains(&n));
    }
}
