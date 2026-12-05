//! Python bindings: the native module `openanonymizer._openanonymizer`, re-exported by the `openanonymizer`
//! package. `Redactor().redact_text(t)` returns the redacted text and its matches, `Redactor().redact_messages(m)`
//! the redacted chat request and its placeholder mapping. `Redactor(mode="full")` adds the judge
//! model, from `judge_model=`, else the directory in `OPENANONYMIZER_JUDGE_DIR`, else the published model in
//! the local cache (downloaded on first use, or ahead of time with `download_model()`), on Microsoft's ONNX Runtime
//! library: `onnxruntime=`, else `ORT_DYLIB_PATH`, else the installed `onnxruntime` package (the `model` extra,
//! found by `openanonymizer._runtime`), else the model directory. `Redactor(replace="surrogate")` replaces values
//! by surrogates (`surrogate_profile="invalid"` or `"valid"`), and `redact_release(t)` returns the values-free
//! result and its mapping apart.
use openanonymizer_core as engine;
use pyo3::create_exception;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::IntoPyDict;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::Once;

create_exception!(
    openanonymizer,
    InputTooLargeError,
    PyValueError,
    "The input is longer than the redactor's max_input_bytes; nothing was analysed."
);
create_exception!(
    openanonymizer,
    IncompleteScanError,
    PyValueError,
    "A rule reached its step limit, so the scan stopped early, and the redactor's limit_policy is \"refuse\" (or \
     \"report\" for redact_text and analyze, which have no completeness flag)."
);

create_exception!(
    openanonymizer,
    JudgeModelError,
    PyValueError,
    "mode=\"full\" without a usable judge model: its directory or files are missing, the \
     published model is not in the cache and downloading is off (OPENANONYMIZER_OFFLINE), or ONNX Runtime was not \
     found (install openanonymizer[model] or set ORT_DYLIB_PATH)."
);
create_exception!(openanonymizer, JudgeError, PyRuntimeError, "The judge model failed to load or to score a text.");
create_exception!(
    openanonymizer,
    NoRandomError,
    PyValueError,
    "Surrogates without a placeholder_key need random bytes, and the platform gave none."
);
create_exception!(
    openanonymizer,
    ModelDownloadError,
    JudgeModelError,
    "The published judge model could not be downloaded into the cache, or a downloaded file did not match its \
     published SHA-256 and size (it was deleted). A JudgeModelError."
);

/// The date of a `datetime.date` or a `(year, month, day)` tuple; `ValueError` when it is not a calendar date.
fn date_of(v: &Bound<'_, PyAny>) -> PyResult<engine::Date> {
    let (y, m, d): (i32, u32, u32) = if let Ok(t) = v.extract() {
        t
    } else if v.hasattr("year")? && v.hasattr("month")? && v.hasattr("day")? {
        (v.getattr("year")?.extract()?, v.getattr("month")?.extract()?, v.getattr("day")?.extract()?)
    } else {
        return Err(PyTypeError::new_err("today must be a datetime.date or a (year, month, day) tuple"));
    };
    engine::Date::new(y, m, d).map_err(py_error)
}

/// A `limit_policy` name.
fn limit_policy(name: &str) -> PyResult<engine::LimitPolicy> {
    engine::LimitPolicy::from_name(name).ok_or_else(|| {
        PyValueError::new_err(format!("limit_policy must be \"mask\", \"refuse\" or \"report\", got {name:?}"))
    })
}

/// The setting named `names_model`; `ValueError` for another name.
fn names_model(name: &str) -> PyResult<engine::NamesModel> {
    engine::NamesModel::from_name(name).ok_or_else(|| {
        PyValueError::new_err(format!("names_model must be \"auto\", \"always\" or \"off\", got {name:?}"))
    })
}

/// The bytes of a `placeholder_key`: `bytes` as they are, a `str` as UTF-8; `ValueError` when empty.
fn placeholder_key(v: &Bound<'_, PyAny>) -> PyResult<Vec<u8>> {
    let key = if let Ok(s) = v.extract::<String>() {
        s.into_bytes()
    } else if let Ok(b) = v.extract::<&[u8]>() {
        b.to_vec()
    } else {
        return Err(PyTypeError::new_err("placeholder_key must be bytes or str"));
    };
    if key.is_empty() {
        return Err(PyValueError::new_err("placeholder_key must not be empty"));
    }
    Ok(key)
}

/// A `replace` name; `ValueError` otherwise.
fn replace_mode(name: &str) -> PyResult<engine::Replace> {
    engine::Replace::from_name(name).ok_or_else(|| {
        PyValueError::new_err(format!("replace must be \"placeholder\", \"keyed\" or \"surrogate\", got {name:?}"))
    })
}

/// A `surrogate_profile` name; `ValueError` otherwise, whose message names the new name of a former one
/// (`"strict"`, `"utility"`).
fn surrogate_profile(name: &str) -> PyResult<engine::SurrogateProfile> {
    name.parse().map_err(py_error)
}

/// A `placeholder_length` in [`engine::PLACEHOLDER_LENGTHS`]; `ValueError` otherwise.
fn placeholder_length(digits: usize) -> PyResult<usize> {
    let lengths = engine::PLACEHOLDER_LENGTHS;
    if !lengths.contains(&digits) {
        return Err(PyValueError::new_err(format!(
            "placeholder_length must be from {} to {}, got {digits}",
            lengths.start(),
            lengths.end()
        )));
    }
    Ok(digits)
}

/// One finding, with code-point offsets (Python string indices).
#[pyclass(frozen, get_all, skip_from_py_object, module = "openanonymizer")]
#[derive(Clone, Debug)]
struct Match {
    start: usize,
    end: usize,
    #[pyo3(name = "type")]
    typ: String,
    value: String,
    reason: String,
}

#[pymethods]
impl Match {
    fn __repr__(&self) -> String {
        format!(
            "Match(start={}, end={}, type={:?}, value={:?}, reason={:?})",
            self.start, self.end, self.typ, self.value, self.reason
        )
    }
}

impl From<engine::Match> for Match {
    fn from(m: engine::Match) -> Self {
        Match { start: m.start, end: m.end, typ: m.kind, value: m.value, reason: m.reason.as_str().to_owned() }
    }
}

/// The result of `Redactor.redact`.
#[pyclass(frozen, get_all, module = "openanonymizer")]
#[derive(Debug)]
struct Redaction {
    /// The text with every match replaced by its placeholder or surrogate.
    text: String,
    matches: Vec<Match>,
    /// What replaced each match, in the order of `matches`: its placeholder, or its surrogate as written.
    replacements: Vec<String>,
    /// False when a rule reached its step limit and the scan stopped early (see `limit_policy`).
    complete: bool,
}

#[pymethods]
impl Redaction {
    fn __repr__(&self) -> String {
        format!(
            "Redaction(text={:?}, matches=[{} match(es)], complete={})",
            self.text,
            self.matches.len(),
            self.complete
        )
    }
}

/// An immutable, thread-safe redactor. Every method releases the GIL while the engine runs.
#[pyclass(frozen, module = "openanonymizer")]
#[derive(Debug)]
struct Redactor {
    inner: engine::Redactor,
}

#[pymethods]
impl Redactor {
    #[new]
    #[pyo3(signature = (
        *,
        mode = "fast",
        spoken = true,
        cross_message = true,
        today = None,
        max_input_bytes = engine::DEFAULT_MAX_INPUT_BYTES,
        limit_policy = "mask",
        placeholder_key = None,
        placeholder_length = engine::DEFAULT_PLACEHOLDER_LENGTH,
        judge_model = None,
        judge_threads = None,
        onnxruntime = None,
        names = true,
        quasi = false,
        special = false,
        names_model = "auto",
        replace = None,
        surrogate_profile = "invalid"
    ))]
    #[allow(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "the keyword arguments of the Python constructor"
    )]
    fn new(
        py: Python<'_>,
        mode: &str,
        spoken: bool,
        cross_message: bool,
        today: Option<Bound<'_, PyAny>>,
        max_input_bytes: usize,
        limit_policy: &str,
        placeholder_key: Option<Bound<'_, PyAny>>,
        placeholder_length: usize,
        judge_model: Option<PathBuf>,
        judge_threads: Option<usize>,
        onnxruntime: Option<PathBuf>,
        names: bool,
        quasi: bool,
        special: bool,
        names_model: &str,
        replace: Option<&str>,
        surrogate_profile: &str,
    ) -> PyResult<Self> {
        let mode: engine::Mode = mode.parse().map_err(py_error)?;
        let mut b = engine::Redactor::builder()
            .mode(mode)
            .spoken(spoken)
            .cross_message(cross_message)
            .max_input_bytes(max_input_bytes)
            .on_limit(self::limit_policy(limit_policy)?)
            .placeholder_length(self::placeholder_length(placeholder_length)?)
            .names(names)
            .quasi(quasi)
            .special(special)
            .names_model(self::names_model(names_model)?);
        if let Some(t) = today {
            b = b.today(date_of(&t)?);
        }
        if let Some(key) = placeholder_key {
            b = b.placeholder_key(self::placeholder_key(&key)?);
        }
        if let Some(name) = replace {
            b = b.replace(replace_mode(name)?);
        }
        b = b.surrogate_profile(self::surrogate_profile(surrogate_profile)?);
        if let Some(dir) = &judge_model {
            b = b.judge_model(dir);
        }
        if let Some(n) = judge_threads {
            if n == 0 {
                return Err(PyValueError::new_err("judge_threads must be at least 1"));
            }
            b = b.judge_threads(n);
        }
        let searched = mode.judges() && onnxruntime.is_none();
        if let Some(library) = onnxruntime {
            b = b.onnxruntime(library);
        }
        let given = judge_model.is_some() || std::env::var_os(engine::JUDGE_DIR_ENV).is_some_and(|v| !v.is_empty());
        if searched && !given {
            // the published model comes from the cache or a download (about 350 MB): the runtime is looked for
            // first, so a missing runtime is reported before anything is downloaded
            let found: Option<PathBuf> = py
                .import("openanonymizer._runtime")?
                .call_method1("onnxruntime_library", (mode.as_str(),))?
                .extract()?;
            if let Some(library) = found {
                b = b.onnxruntime(library);
            }
            return Ok(Redactor { inner: build(py, b)? });
        }
        // the model is checked first, so a missing model is reported before a missing runtime
        let inner = build(py, b.clone())?;
        if !searched {
            return Ok(Redactor { inner });
        }
        let found: Option<PathBuf> = py
            .import("openanonymizer._runtime")?
            .call_method1("onnxruntime_library", (mode.as_str(), judge_model))?
            .extract()?;
        match found {
            Some(library) => Ok(Redactor { inner: build(py, b.onnxruntime(library))? }),
            None => Ok(Redactor { inner }),
        }
    }

    /// The mode: "fast" or "full".
    #[getter]
    fn mode(&self) -> &'static str {
        self.inner.mode().as_str()
    }

    /// (redacted text, list of Match). When a scan stops early, "mask" returns `<UNSCANNED_1>` and its one
    /// match; "report" raises `IncompleteScanError`, as this method has no completeness flag: use `redact()` to get
    /// the partial result with `complete=False`.
    fn redact_text(&self, py: Python<'_>, text: &str) -> PyResult<(String, Vec<Match>)> {
        let out = run(py, || self.inner.redact(text))?;
        self.require_flagless_complete(out.complete, "redact_text")?;
        Ok((out.text, out.matches.into_iter().map(Match::from).collect()))
    }

    /// The redacted text, the matches and whether the whole text was scanned: a `Redaction`. With
    /// `limit_policy="report"` this (or the JSON) is how a caller learns that a scan stopped early.
    fn redact(&self, py: Python<'_>, text: &str) -> PyResult<Redaction> {
        let out = run(py, || self.inner.redact(text))?;
        Ok(Redaction {
            text: out.text,
            matches: out.matches.into_iter().map(Match::from).collect(),
            replacements: out.replacements,
            complete: out.complete,
        })
    }

    /// The matches, without redacting. Like `redact_text`, a scan that stopped early gives the one UNSCANNED match
    /// under "mask" and raises `IncompleteScanError` under "report".
    fn analyze(&self, py: Python<'_>, text: &str) -> PyResult<Vec<Match>> {
        let found = run(py, || self.inner.analyze(text))?;
        self.require_flagless_complete(found.complete, "analyze")?;
        Ok(found.matches.into_iter().map(Match::from).collect())
    }

    /// The engine's JSON result (byte-identical across all bindings).
    fn redact_text_json(&self, py: Python<'_>, text: &str) -> PyResult<String> {
        run(py, || self.inner.redact_text_json(text))
    }

    /// (redacted messages, info) for a chat request, a list of message dicts: one placeholder mapping for every
    /// message, and values split across two consecutive user messages. `info`
    /// holds `findings` (each also with `part` and UTF-8 byte offsets), `placeholders` (`replacements` in surrogate
    /// mode), `texts` and `engine_ms`.
    /// The messages go through `json`: a value it cannot serialise raises its `TypeError`.
    fn redact_messages<'py>(
        &self,
        py: Python<'py>,
        messages: &Bound<'py, PyAny>,
    ) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        let json = py.import("json")?;
        // non-ASCII text stays as it is (the size limit counts its UTF-8 bytes, not \u escapes); NaN and
        // infinities, which are not JSON, raise ValueError here
        let options = [("ensure_ascii", false), ("allow_nan", false)].into_py_dict(py)?;
        let request: String = json.call_method("dumps", (messages,), Some(&options))?.extract()?;
        let t0 = std::time::Instant::now();
        let out = run(py, || self.inner.redact_messages_json(&request))?;
        let engine_ms = (t0.elapsed().as_secs_f64() * 1e6).round() / 1e3;
        let info = json.call_method1("loads", (out,))?;
        let redacted = info.get_item("messages")?;
        info.del_item("messages")?;
        info.set_item("engine_ms", engine_ms)?;
        Ok((redacted, info))
    }

    /// The engine's JSON result for a chat request given as JSON (byte-identical across all bindings).
    fn redact_messages_json(&self, py: Python<'_>, request: &str) -> PyResult<String> {
        run(py, || self.inner.redact_messages_json(request))
    }

    /// Many texts on all cores (the GIL is released). A text the engine refuses raises its error for the batch.
    #[allow(clippy::needless_pass_by_value, reason = "PyO3 extracts a Python list as an owned Vec")]
    fn redact_batch_json(&self, py: Python<'_>, texts: Vec<String>) -> PyResult<Vec<String>> {
        run(py, || self.inner.redact_batch_json(&texts).into_iter().collect())
    }

    /// The largest input a call accepts, in UTF-8 bytes.
    #[getter]
    fn max_input_bytes(&self) -> usize {
        self.inner.max_input_bytes()
    }

    /// Whether placeholders are keyed (`<TYPE_hex>`, with a `placeholder_key`) rather than numbered.
    #[getter]
    fn keyed_placeholders(&self) -> bool {
        self.inner.keyed_placeholders()
    }

    /// What a match is replaced by: "placeholder", "keyed" or "surrogate".
    #[getter]
    fn replace(&self) -> &'static str {
        self.inner.replace().as_str()
    }

    /// The surrogate profile: "invalid" or "valid".
    #[getter]
    fn surrogate_profile(&self) -> &'static str {
        self.inner.surrogate_profile().as_str()
    }

    /// (release, mapping): the values-free JSON result of `text` (offsets into the redacted text) and, apart from
    /// it, the JSON mapping from each replacement to its original value. Store the mapping separately, under the
    /// custody of the key: whoever holds it can restore the originals. Both byte-identical across all bindings.
    fn redact_release(&self, py: Python<'_>, text: &str) -> PyResult<(String, String)> {
        run(py, || {
            let mut mapping = engine::Mapping::new();
            let release = self.inner.redact_release_json(text, &mut mapping)?;
            Ok((release, mapping.to_json()))
        })
    }

    /// The values-free run manifest of `results`, JSON results of this redactor (`redact_text_json`, the release
    /// of `redact_release`, `redact_messages_json`): options, key fingerprint, per-type counts and what the
    /// replacements keep. `ValueError` for a string that is not such a result.
    #[allow(clippy::needless_pass_by_value, reason = "PyO3 extracts a Python list as an owned Vec")]
    fn manifest(&self, py: Python<'_>, results: Vec<String>) -> PyResult<String> {
        run(py, || self.inner.manifest_json(&results))
    }

    /// Compile the pattern tables now instead of on first use.
    fn warm_up(&self, py: Python<'_>) -> PyResult<()> {
        run(py, || {
            self.inner.warm_up();
            Ok(())
        })
    }
}

/// Build a redactor with the GIL released: in a judge mode this may download the published model.
fn build(py: Python<'_>, b: engine::RedactorBuilder) -> PyResult<engine::Redactor> {
    run(py, move || b.try_build())
}

/// Download the published judge model of `mode="full"` into the cache, unless the cache already
/// holds it (checked by SHA-256), and return its directory. `cache_dir` replaces the cache root
/// (`OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the platform's cache directory); the model is in
/// `<root>/judge/<revision>/`. The GIL is released while it runs.
#[pyfunction]
#[pyo3(signature = (cache_dir = None))]
fn download_model(py: Python<'_>, cache_dir: Option<PathBuf>) -> PyResult<PathBuf> {
    run(py, move || engine::download_model(cache_dir.as_deref()))
}

/// Run an engine call with the GIL released. An internal panic becomes a `RuntimeError` with a fixed message: the
/// panic's own message may quote the input text.
fn run<T: Send>(py: Python<'_>, f: impl FnOnce() -> Result<T, engine::Error> + Send) -> PyResult<T> {
    match py.detach(|| catch_unwind(AssertUnwindSafe(f))) {
        Ok(result) => result.map_err(py_error),
        Err(_) => Err(PyRuntimeError::new_err("openanonymizer: internal engine error")),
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

/// The error of a scan that stopped early, from a method whose result cannot say so.
impl Redactor {
    /// Methods without a completeness flag cannot hand back a partial result: under "report" an early stop is an
    /// error. "mask" has already replaced the text, and "refuse" never reaches here.
    fn require_flagless_complete(&self, complete: bool, method: &str) -> PyResult<()> {
        if complete || self.inner.on_limit() != engine::LimitPolicy::Report {
            return Ok(());
        }
        Err(incomplete_without_flag(method))
    }
}

fn incomplete_without_flag(method: &str) -> PyErr {
    IncompleteScanError::new_err(format!(
        "the scan stopped early at a rule's step limit and {method}() has no completeness flag: use redact() or \
         redact_text_json() to get the partial result with complete=False"
    ))
}

/// The Python exception of an engine error: a `ValueError` or a subclass of it.
#[allow(clippy::needless_pass_by_value, reason = "used as map_err(py_error), which hands over the error")]
fn py_error(e: engine::Error) -> PyErr {
    match e {
        engine::Error::InputTooLarge { .. } => InputTooLargeError::new_err(e.to_string()),
        engine::Error::Incomplete => IncompleteScanError::new_err(e.to_string()),
        engine::Error::JudgeModel { .. } => JudgeModelError::new_err(e.to_string()),
        engine::Error::Judge { .. } => JudgeError::new_err(e.to_string()),
        engine::Error::ModelDownload { .. } => ModelDownloadError::new_err(e.to_string()),
        engine::Error::NoRandom => NoRandomError::new_err(e.to_string()),
        _ => PyValueError::new_err(e.to_string()),
    }
}

#[pymodule(name = "_openanonymizer")]
fn python_module(m: &Bound<'_, PyModule>) -> PyResult<()> {
    quiet_panics();
    m.add_class::<Redactor>()?;
    m.add_class::<Match>()?;
    m.add_class::<Redaction>()?;
    m.add("InputTooLargeError", m.py().get_type::<InputTooLargeError>())?;
    m.add("IncompleteScanError", m.py().get_type::<IncompleteScanError>())?;
    m.add("JudgeModelError", m.py().get_type::<JudgeModelError>())?;
    m.add("JudgeError", m.py().get_type::<JudgeError>())?;
    m.add("ModelDownloadError", m.py().get_type::<ModelDownloadError>())?;
    m.add("NoRandomError", m.py().get_type::<NoRandomError>())?;
    m.add_function(wrap_pyfunction!(download_model, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
