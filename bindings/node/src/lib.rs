//! Node.js bindings (napi-rs), published as the npm package `openanonymizer`.
//!
//! Offsets in the JSON are code points and UTF-8 bytes; JS strings index UTF-16 code units, so callers convert or
//! use the redacted text.
//!
//! An internal engine panic becomes a JS exception with the code `ERR_INTERNAL` and a fixed message (a panic's own
//! message may quote the input text) instead of aborting the Node process; every export is also marked
//! `catch_unwind` for panics outside the engine. Engine errors are thrown as `Error`s with a `code`:
//! `ERR_INPUT_TOO_LARGE`, `ERR_INCOMPLETE_SCAN` (a scan stopped early under `limitPolicy: "refuse"`),
//! `ERR_JUDGE_MODEL` (Full mode without a usable judge model), `ERR_MODEL_DOWNLOAD` (the published
//! judge model could not be downloaded, or a downloaded file failed its SHA-256 check), `ERR_JUDGE` (the judge model
//! failed on a text), `ERR_NO_RANDOM` (surrogates without a key and no random source), or `InvalidArg` for a
//! malformed chat request or option.
//!
//! `downloadModel(cacheDir?)` fetches the published judge model into the cache ahead of time, on a worker thread,
//! and resolves to its directory.
// napi hands JS arguments over as owned values (String, Vec<String>), so the exports take them by value.
#![allow(clippy::needless_pass_by_value)]
use napi::bindgen_prelude::{AsyncTask, Either, Uint8Array};
use napi::{Env, JsString, Status, Task};
use napi_derive::napi;
use openanonymizer_core as engine;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

/// The `code` of the error thrown for an input over `maxInputBytes`.
const CODE_INPUT_TOO_LARGE: &str = "ERR_INPUT_TOO_LARGE";
/// The `code` of the error thrown when a scan stops early under `limitPolicy: "refuse"`.
const CODE_INCOMPLETE: &str = "ERR_INCOMPLETE_SCAN";
/// The `code` of the error thrown for an internal engine error (a caught panic).
const CODE_INTERNAL: &str = "ERR_INTERNAL";
/// The `code` of the error thrown by the constructor in a judge mode without a usable model.
const CODE_JUDGE_MODEL: &str = "ERR_JUDGE_MODEL";
/// The `code` of the error thrown when the judge model fails to load or to score a text.
const CODE_JUDGE: &str = "ERR_JUDGE";
/// The `code` of the error thrown when the published judge model cannot be downloaded or fails its check.
const CODE_MODEL_DOWNLOAD: &str = "ERR_MODEL_DOWNLOAD";
/// The `code` of the error thrown when surrogates without a key find no random source.
const CODE_NO_RANDOM: &str = "ERR_NO_RANDOM";

/// Options of `new Redactor(options)`; every field is optional.
#[napi(object)]
#[derive(Default)]
pub struct RedactorOptions {
    /// The largest input a call accepts, in UTF-8 bytes (default 10 MiB). A larger one throws with code
    /// `ERR_INPUT_TOO_LARGE` before any work is done.
    pub max_input_bytes: Option<f64>,
    /// What a call does when a rule reaches its step limit and the scan of a text stops early: `"mask"` (default:
    /// the whole text becomes `<UNSCANNED_n>`), `"refuse"` (throw `ERR_INCOMPLETE_SCAN`) or `"report"` (return what
    /// was found; the JSON says `"complete": false`).
    pub limit_policy: Option<String>,
    /// A key (a non-empty string, taken as UTF-8, or bytes) that names each placeholder `<TYPE_hex>` instead of
    /// `<TYPE_n>`: the first `placeholderLength` hex digits of HMAC-SHA256(key, type + "\x1f" + value), the same in
    /// every call and process that uses the key.
    pub placeholder_key: Option<Either<String, Uint8Array>>,
    /// The number of hex digits of a keyed placeholder, from 8 to 16 (default 12).
    pub placeholder_length: Option<f64>,
    /// `"fast"` (default: the rules alone) or `"full"` (also the judge model on the shapes the rules left
    /// uncovered, and its name tagger); the former names `"precise"`, `"strict"` and `"balanced"` are refused.
    pub mode: Option<String>,
    /// The judge model directory (`tokenizer.json` and `model_int8.onnx`) of full mode;
    /// default: the `OPENANONYMIZER_JUDGE_DIR` environment variable, else the published model in the local cache,
    /// downloaded by the constructor when it is not there (see `downloadModel`).
    pub judge_model: Option<String>,
    /// The threads the judge model runs on (default: the cores, at most 8).
    pub judge_threads: Option<f64>,
    /// The ONNX Runtime library the judge model runs on: a path to Microsoft's `libonnxruntime.so`,
    /// `libonnxruntime.dylib` or `onnxruntime.dll`. Default (`index.js`): `ORT_DYLIB_PATH`, else the library of the
    /// installed `onnxruntime-node` package, else the one in the model directory.
    pub onnxruntime: Option<String>,
    /// Detect people's names (`PERSON`) from labelled fields, letters, chat speakers, e-mail display names and
    /// running text (default true).
    pub names: Option<bool>,
    /// Whether full mode runs the judge model's name tagger: `"auto"` (default: when the model has one), `"off"`,
    /// `"always"` (an error without one).
    pub names_model: Option<String>,
    /// Detect quasi-identifiers (`QUASI_*`: age, gender, nationality, occupation, place) in labelled fields of a text
    /// that names a person (default false).
    pub quasi: Option<bool>,
    /// Detect special categories (`SPECIAL_*`: health, religion, ethnicity, criminal record, politics, biometrics)
    /// in labelled fields of a text that names a person (default false).
    pub special: Option<bool>,
    /// What a match is replaced by: `"placeholder"`, `"keyed"` (the default with a `placeholderKey`) or
    /// `"surrogate"` (a fake value of the same type, country and layout where a rule exists).
    pub replace: Option<String>,
    /// How much a surrogate keeps: `"invalid"` (default: deliberately invalid values) or `"valid"` (valid values,
    /// which may be a real person's); the former names `"strict"` and `"utility"` are refused.
    pub surrogate_profile: Option<String>,
}

/// The result of `redactRelease`: the values-free release and, to be stored apart, its mapping.
#[napi(object)]
#[derive(Debug)]
pub struct Release {
    /// The JSON result without the original values; offsets point into the redacted text.
    pub release: String,
    /// The JSON mapping from each replacement to its original value.
    pub mapping: String,
}

impl fmt::Debug for RedactorOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedactorOptions")
            .field("max_input_bytes", &self.max_input_bytes)
            .field("limit_policy", &self.limit_policy)
            .field("placeholder_key", &self.placeholder_key.as_ref().map(|_| ".."))
            .field("placeholder_length", &self.placeholder_length)
            .field("mode", &self.mode)
            .field("judge_model", &self.judge_model)
            .field("judge_threads", &self.judge_threads)
            .field("onnxruntime", &self.onnxruntime)
            .field("names", &self.names)
            .field("names_model", &self.names_model)
            .field("quasi", &self.quasi)
            .field("special", &self.special)
            .field("replace", &self.replace)
            .field("surrogate_profile", &self.surrogate_profile)
            .finish()
    }
}

/// An immutable redactor; one instance can serve every request.
#[napi]
#[derive(Debug)]
pub struct Redactor {
    inner: engine::Redactor,
}

#[napi]
impl Redactor {
    /// A redactor with the given options.
    ///
    /// # Errors
    /// `InvalidArg` for a `maxInputBytes` that is not a non-negative integer, an unknown `limitPolicy`, `mode` or
    /// `namesModel`, an
    /// empty `placeholderKey`, a `placeholderLength` that is not an integer from 8 to 16 or a `judgeThreads` that is
    /// not a positive integer; `ERR_JUDGE_MODEL` in a judge mode without a usable model; `ERR_MODEL_DOWNLOAD` when
    /// the published model cannot be downloaded or fails its check.
    #[napi(constructor, catch_unwind)]
    pub fn new(env: Env, options: Option<RedactorOptions>) -> napi::Result<Self> {
        quiet_panics();
        let options = options.unwrap_or_default();
        let mut b = engine::Redactor::builder();
        if let Some(n) = options.max_input_bytes {
            b = b.max_input_bytes(byte_count(n)?);
        }
        if let Some(p) = options.limit_policy {
            b = b.on_limit(limit_policy(&p)?);
        }
        if let Some(key) = options.placeholder_key {
            b = b.placeholder_key(placeholder_key(&key)?);
        }
        if let Some(n) = options.placeholder_length {
            b = b.placeholder_length(placeholder_length(n)?);
        }
        if let Some(name) = options.replace {
            b = b.replace(engine::Replace::from_name(&name).ok_or_else(|| {
                invalid(format!("replace must be \"placeholder\", \"keyed\" or \"surrogate\", got {name:?}"))
            })?);
        }
        if let Some(name) = options.surrogate_profile {
            b = b.surrogate_profile(
                name.parse().map_err(|e: engine::Error| napi::Error::new(Status::InvalidArg, e.to_string()))?,
            );
        }
        b = b
            .names(options.names.unwrap_or(true))
            .quasi(options.quasi.unwrap_or(false))
            .special(options.special.unwrap_or(false));
        if let Some(m) = options.names_model {
            b = b.names_model(names_model(&m)?);
        }
        if let Some(m) = options.mode {
            b = b.mode(m.parse().map_err(|e: engine::Error| napi::Error::new(Status::InvalidArg, e.to_string()))?);
        }
        if let Some(dir) = options.judge_model {
            b = b.judge_model(dir);
        }
        if let Some(n) = options.judge_threads {
            b = b.judge_threads(judge_threads(n)?);
        }
        if let Some(library) = options.onnxruntime {
            b = b.onnxruntime(library);
        }
        Ok(Redactor { inner: b.try_build().map_err(|e| throw(env, &e))? })
    }

    /// The mode: `"fast"` or `"full"`.
    #[napi(getter)]
    #[must_use]
    pub fn mode(&self) -> String {
        self.inner.mode().as_str().to_owned()
    }

    /// Whether placeholders are keyed (`<TYPE_hex>`) rather than numbered.
    #[napi(getter)]
    #[must_use]
    pub fn keyed_placeholders(&self) -> bool {
        self.inner.keyed_placeholders()
    }

    /// What a match is replaced by: `"placeholder"`, `"keyed"` or `"surrogate"`.
    #[napi(getter)]
    #[must_use]
    pub fn replace(&self) -> String {
        self.inner.replace().as_str().to_owned()
    }

    /// The surrogate profile: `"invalid"` or `"valid"`.
    #[napi(getter)]
    #[must_use]
    pub fn surrogate_profile(&self) -> String {
        self.inner.surrogate_profile().as_str().to_owned()
    }

    /// The largest input a call accepts, in UTF-8 bytes.
    #[napi(getter)]
    #[must_use]
    #[allow(clippy::cast_precision_loss, reason = "a JS number is an f64; byte limits are far below 2^53")]
    pub fn max_input_bytes(&self) -> f64 {
        self.inner.max_input_bytes() as f64
    }

    /// `{"text": redacted, "matches": [...], "complete": bool}` (byte-identical across all bindings). `complete` is
    /// false when a scan stopped early at a rule's step limit and the policy masked the text or reported what was
    /// found.
    ///
    /// # Errors
    /// `ERR_INPUT_TOO_LARGE` for an input over `maxInputBytes`, `ERR_INCOMPLETE_SCAN` when a scan stopped early
    /// under `limitPolicy: "refuse"`.
    #[napi(catch_unwind)]
    pub fn redact_text_json(&self, env: Env, text: String) -> napi::Result<String> {
        run(env, || self.inner.redact_text_json(&text))
    }

    /// Redact a chat request (a JSON array of `{"role", "content"}` messages) with one placeholder mapping, finding
    /// values split across two consecutive user messages: `{"messages", "findings", "placeholders", "texts",
    /// "complete"}` (byte-identical across all bindings).
    ///
    /// # Errors
    /// `InvalidArg` when the request is not a JSON array of message objects, otherwise as `redactTextJson`.
    #[napi(catch_unwind)]
    pub fn redact_messages_json(&self, env: Env, request: String) -> napi::Result<String> {
        run(env, || self.inner.redact_messages_json(&request))
    }

    /// Many texts on all cores in one call (it still blocks the calling JS thread).
    ///
    /// # Errors
    /// The first text the engine refuses throws its error for the whole batch.
    #[napi(catch_unwind)]
    pub fn redact_batch_json(&self, env: Env, texts: Vec<String>) -> napi::Result<Vec<String>> {
        run(env, || self.inner.redact_batch_json(&texts).into_iter().collect())
    }

    /// `{release, mapping}`: the values-free JSON result of `text` (offsets into the redacted text) and, apart from
    /// it, the JSON mapping from each replacement to its original value (byte-identical across all bindings).
    ///
    /// # Errors
    /// As `redactTextJson`.
    #[napi(catch_unwind)]
    pub fn redact_release(&self, env: Env, text: String) -> napi::Result<Release> {
        run(env, || {
            let mut mapping = engine::Mapping::new();
            let release = self.inner.redact_release_json(&text, &mut mapping)?;
            Ok(Release { release, mapping: mapping.to_json() })
        })
    }

    /// The values-free run manifest of `results`, JSON results of this redactor (byte-identical across all
    /// bindings).
    ///
    /// # Errors
    /// `InvalidArg` for a string that is not such a result.
    #[napi(catch_unwind)]
    pub fn manifest(&self, env: Env, results: Vec<String>) -> napi::Result<String> {
        run(env, || self.inner.manifest_json(&results))
    }

    /// Compile the pattern tables now instead of on first use.
    ///
    /// # Errors
    /// `ERR_INTERNAL` on an internal engine error.
    #[napi(catch_unwind)]
    pub fn warm_up(&self, env: Env) -> napi::Result<()> {
        run(env, || {
            self.inner.warm_up();
            Ok(())
        })
    }
}

/// Run an engine call; an engine error or an internal panic is thrown as a JS error.
fn run<T>(env: Env, f: impl FnOnce() -> Result<T, engine::Error>) -> napi::Result<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(|e| throw(env, &e)),
        Err(_) => Err(throw_with_code(env, "openanonymizer: internal engine error", CODE_INTERNAL)),
    }
}

/// Report a panic by its location only, so no input text reaches stderr (installed once, for this library's
/// own panics).
fn quiet_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| eprintln!("openanonymizer: internal error at {:?}", info.location())));
    });
}

/// A byte count from a JS number: a non-negative integer, saturated at `usize::MAX`.
fn byte_count(n: f64) -> napi::Result<usize> {
    if n.is_nan() || n < 0.0 || n.fract() != 0.0 {
        return Err(napi::Error::new(
            Status::InvalidArg,
            format!("maxInputBytes must be a non-negative integer, got {n}"),
        ));
    }
    // a float-to-int cast saturates; integers up to 2^53 are exact, and the checks above rule out the rest
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bytes = n as usize;
    Ok(bytes)
}

/// The bytes of a `placeholderKey`: a string as UTF-8, or the bytes of a `Uint8Array` (a `Buffer` is one).
fn placeholder_key(key: &Either<String, Uint8Array>) -> napi::Result<Vec<u8>> {
    let bytes = match key {
        Either::A(s) => s.as_bytes().to_vec(),
        Either::B(b) => b.to_vec(),
    };
    if bytes.is_empty() {
        return Err(napi::Error::new(Status::InvalidArg, "placeholderKey must not be empty"));
    }
    Ok(bytes)
}

/// A `placeholderLength`: an integer in [`engine::PLACEHOLDER_LENGTHS`].
fn placeholder_length(n: f64) -> napi::Result<usize> {
    let lengths = engine::PLACEHOLDER_LENGTHS;
    // a float-to-int cast drops the fraction and saturates: a fraction (or NaN) is refused first
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let digits = n as usize;
    if n.fract() != 0.0 || !lengths.contains(&digits) {
        return Err(napi::Error::new(
            Status::InvalidArg,
            format!("placeholderLength must be an integer from {} to {}, got {n}", lengths.start(), lengths.end()),
        ));
    }
    Ok(digits)
}

/// A `judgeThreads`: a positive integer.
fn judge_threads(n: f64) -> napi::Result<usize> {
    if n.is_nan() || n < 1.0 || n.fract() != 0.0 {
        return Err(napi::Error::new(Status::InvalidArg, format!("judgeThreads must be a positive integer, got {n}")));
    }
    // a float-to-int cast saturates; the checks above leave only positive integers
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let threads = n as usize;
    Ok(threads)
}

fn invalid(message: String) -> napi::Error {
    napi::Error::new(Status::InvalidArg, message)
}

fn names_model(name: &str) -> napi::Result<engine::NamesModel> {
    engine::NamesModel::from_name(name).ok_or_else(|| {
        napi::Error::new(
            Status::InvalidArg,
            format!("namesModel must be \"auto\", \"always\" or \"off\", got {name:?}"),
        )
    })
}

fn limit_policy(name: &str) -> napi::Result<engine::LimitPolicy> {
    engine::LimitPolicy::from_name(name).ok_or_else(|| {
        napi::Error::new(
            Status::InvalidArg,
            format!("limitPolicy must be \"mask\", \"refuse\" or \"report\", got {name:?}"),
        )
    })
}

/// Throw the JS error of an engine error, and return the marker that tells napi an exception is pending.
fn throw(env: Env, e: &engine::Error) -> napi::Error {
    let code = match e {
        engine::Error::InputTooLarge { .. } => CODE_INPUT_TOO_LARGE,
        engine::Error::Incomplete => CODE_INCOMPLETE,
        engine::Error::JudgeModel { .. } => CODE_JUDGE_MODEL,
        engine::Error::Judge { .. } => CODE_JUDGE,
        engine::Error::ModelDownload { .. } => CODE_MODEL_DOWNLOAD,
        engine::Error::Request { .. } | engine::Error::InvalidOption { .. } => Status::InvalidArg.as_ref(),
        engine::Error::NoRandom => CODE_NO_RANDOM,
        _ => Status::GenericFailure.as_ref(),
    };
    throw_with_code(env, &e.to_string(), code)
}

/// Throw a JS error with `message` and `code`, and return the marker that tells napi an exception is pending.
fn throw_with_code(env: Env, message: &str, code: &str) -> napi::Error {
    match env.throw_error(message, Some(code)) {
        Ok(()) => napi::Error::new(Status::PendingException, message),
        Err(err) => err,
    }
}

/// The download of `downloadModel`, run on a worker thread of the libuv pool.
#[derive(Debug)]
pub struct DownloadModel {
    cache_dir: Option<String>,
    /// The engine error of a failed download, for the `code` of the rejection.
    error: Option<engine::Error>,
}

impl Task for DownloadModel {
    type Output = String;
    type JsValue = JsString;

    fn compute(&mut self) -> napi::Result<String> {
        let cache_dir = self.cache_dir.as_deref().map(std::path::Path::new);
        match catch_unwind(AssertUnwindSafe(|| engine::download_model(cache_dir))) {
            Ok(Ok(dir)) => Ok(dir.to_string_lossy().into_owned()),
            Ok(Err(e)) => {
                let message = e.to_string();
                self.error = Some(e);
                Err(napi::Error::new(Status::GenericFailure, message))
            }
            Err(_) => Err(napi::Error::new(Status::GenericFailure, "openanonymizer: internal engine error")),
        }
    }

    fn resolve(&mut self, env: Env, dir: String) -> napi::Result<JsString> {
        env.create_string(&dir)
    }

    fn reject(&mut self, env: Env, err: napi::Error) -> napi::Result<JsString> {
        let code = match &self.error {
            Some(engine::Error::ModelDownload { .. }) => CODE_MODEL_DOWNLOAD,
            Some(engine::Error::JudgeModel { .. }) => CODE_JUDGE_MODEL,
            Some(_) => Status::GenericFailure.as_ref(),
            None => CODE_INTERNAL,
        };
        let mut error = env.create_error(napi::Error::new(Status::GenericFailure, err.reason.clone()))?;
        error.set_named_property("code", env.create_string(code)?)?;
        Err(napi::Error::from(error.into_unknown()))
    }
}

/// Download the published judge model of full mode into the cache, unless the cache already
/// holds it (checked by SHA-256), on a worker thread. Resolves to the model directory, `<root>/judge/<revision>/`,
/// where `<root>` is `cacheDir`, else `OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the platform's cache
/// directory. Rejects with `code` `ERR_MODEL_DOWNLOAD` when a download fails or a file does not match, and
/// `ERR_JUDGE_MODEL` offline (`OPENANONYMIZER_OFFLINE`) without the model in the cache.
#[napi(ts_return_type = "Promise<string>")]
#[must_use]
pub fn download_model(cache_dir: Option<String>) -> AsyncTask<DownloadModel> {
    AsyncTask::new(DownloadModel { cache_dir, error: None })
}

/// The engine version.
#[napi]
#[must_use]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
