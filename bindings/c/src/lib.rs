//! C ABI for OpenAnonymizer (used by the Go binding through cgo, and by any FFI).
//!
//! Strings are UTF-8. Every string returned by this library is freed with [`openanonymizer_string_free`]. An
//! [`OpenAnonymizerRedactor`] is immutable and thread-safe: share one handle across threads.
//!
//! No panic crosses the ABI: an internal error is caught and reported as `OPENANONYMIZER_ERR_INTERNAL`, so a bad
//! input fails the call instead of aborting the host process. A panic is reported on stderr by its location only:
//! its message could quote the input text.
//!
//! The header `openanonymizer.h` is generated with cbindgen (`bindings/c/cbindgen.toml`).
use openanonymizer_core as engine;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

/// The call succeeded.
pub const OPENANONYMIZER_OK: i32 = 0;
/// A required pointer argument was NULL, or `len` exceeds `PTRDIFF_MAX`.
pub const OPENANONYMIZER_ERR_NULL_ARG: i32 = 1;
/// The input text is not valid UTF-8.
pub const OPENANONYMIZER_ERR_INVALID_UTF8: i32 = 2;
/// The engine failed internally (a caught panic); the redactor is still usable.
pub const OPENANONYMIZER_ERR_INTERNAL: i32 = 3;
/// The chat request is not a JSON array of message objects.
pub const OPENANONYMIZER_ERR_INVALID_REQUEST: i32 = 4;
/// The input is longer than the redactor's `max_input_bytes`; nothing was analysed.
pub const OPENANONYMIZER_ERR_INPUT_TOO_LARGE: i32 = 5;
/// A rule reached its step limit, so the scan of a text stopped early, and the redactor's `limit_policy` is
/// `OPENANONYMIZER_LIMIT_REFUSE`.
pub const OPENANONYMIZER_ERR_INCOMPLETE: i32 = 6;
/// Full mode without a usable judge model: its directory or files are missing, or the published model
/// is not in the cache and downloading is off (`OPENANONYMIZER_OFFLINE`).
pub const OPENANONYMIZER_ERR_JUDGE_MODEL: i32 = 7;
/// The judge model failed to load or to score a text.
pub const OPENANONYMIZER_ERR_JUDGE: i32 = 8;
/// A mode other than the `OPENANONYMIZER_MODE_*` constants (1 included: the former Balanced mode, now
/// `OPENANONYMIZER_MODE_FULL`).
pub const OPENANONYMIZER_ERR_INVALID_MODE: i32 = 9;
/// The published judge model could not be downloaded into the cache, or a downloaded file did not match its
/// published SHA-256 and size (it was deleted).
pub const OPENANONYMIZER_ERR_MODEL_DOWNLOAD: i32 = 10;
/// A replacement or surrogate profile other than the `OPENANONYMIZER_REPLACE_*` and `OPENANONYMIZER_SURROGATE_*`
/// constants, keyed placeholders without a placeholder key, or results that are not this library's JSON results.
pub const OPENANONYMIZER_ERR_INVALID_OPTION: i32 = 11;
/// Surrogates without a placeholder key need a random key, and no random source was available.
pub const OPENANONYMIZER_ERR_NO_RANDOM: i32 = 12;

/// `replace`: numbered placeholders, `<TYPE_n>` (the default).
pub const OPENANONYMIZER_REPLACE_PLACEHOLDER: i32 = 0;
/// `replace`: keyed placeholders, `<TYPE_hex>` (needs a placeholder key).
pub const OPENANONYMIZER_REPLACE_KEYED: i32 = 1;
/// `replace`: surrogates, fake values of the same type, country and layout where a rule exists, else placeholders.
pub const OPENANONYMIZER_REPLACE_SURROGATE: i32 = 2;

/// `profile`: surrogates keep the layout but are deliberately invalid (the default; formerly
/// `OPENANONYMIZER_SURROGATE_STRICT`, the same value).
pub const OPENANONYMIZER_SURROGATE_INVALID: i32 = 0;
/// `profile`: surrogates are valid values, which may be a real person's (formerly
/// `OPENANONYMIZER_SURROGATE_UTILITY`, the same value).
pub const OPENANONYMIZER_SURROGATE_VALID: i32 = 1;

/// `mode`: the rules alone (the default of every redactor).
pub const OPENANONYMIZER_MODE_FAST: i32 = 0;
/// `mode`: the rules, then the judge model on the shapes they left uncovered (threshold 0.70), and its name tagger
/// (`openanonymizer_redactor_with_names_model`). The value 1, the former Balanced mode, is now invalid.
pub const OPENANONYMIZER_MODE_FULL: i32 = 2;

/// `limit_policy`: replace a text whose scan stopped early by one `<UNSCANNED_n>` placeholder (the default).
pub const OPENANONYMIZER_LIMIT_MASK: i32 = 0;
/// `limit_policy`: fail the call with `OPENANONYMIZER_ERR_INCOMPLETE`.
pub const OPENANONYMIZER_LIMIT_REFUSE: i32 = 1;
/// `limit_policy`: return what was found; the JSON says `"complete": false`.
pub const OPENANONYMIZER_LIMIT_REPORT: i32 = 2;

/// `names_model`: run the judge model's name tagger in Full mode when the model has one (the default of every
/// redactor; a model without one runs the judge alone).
pub const OPENANONYMIZER_NAMES_MODEL_AUTO: i32 = 0;
/// `names_model`: never run it; people's names and organisations come from the rules alone.
pub const OPENANONYMIZER_NAMES_MODEL_OFF: i32 = 1;
/// `names_model`: always run it; a judge model without one fails every call of those modes with
/// `OPENANONYMIZER_ERR_JUDGE`.
pub const OPENANONYMIZER_NAMES_MODEL_ALWAYS: i32 = 2;

/// An opaque redactor handle.
#[derive(Debug)]
pub struct OpenAnonymizerRedactor {
    inner: engine::Redactor,
}

/// Options for `openanonymizer_redactor_new_with`. Start from `openanonymizer_options_default()` and change the
/// fields you need, so a field added later keeps its default.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OpenAnonymizerOptions {
    /// The largest input a call accepts, in UTF-8 bytes (default 10 MiB); a larger one fails with
    /// `OPENANONYMIZER_ERR_INPUT_TOO_LARGE`. `SIZE_MAX` turns the check off.
    pub max_input_bytes: usize,
    /// What a call does when a rule reaches its step limit: `OPENANONYMIZER_LIMIT_MASK` (default),
    /// `OPENANONYMIZER_LIMIT_REFUSE` or `OPENANONYMIZER_LIMIT_REPORT`.
    pub limit_policy: i32,
}

/// The default options.
#[no_mangle]
pub extern "C" fn openanonymizer_options_default() -> OpenAnonymizerOptions {
    OpenAnonymizerOptions { max_input_bytes: engine::DEFAULT_MAX_INPUT_BYTES, limit_policy: OPENANONYMIZER_LIMIT_MASK }
}

/// A new redactor (mode "fast") with the default options, or NULL on an internal error. Free it with
/// `openanonymizer_redactor_free`.
#[no_mangle]
pub extern "C" fn openanonymizer_redactor_new() -> *mut OpenAnonymizerRedactor {
    new_redactor(&openanonymizer_options_default())
}

/// A new redactor (mode "fast") with `options` (NULL: the defaults), or NULL on an internal error or an unknown
/// `limit_policy`. Free it with `openanonymizer_redactor_free`.
///
/// # Safety
/// `options` is NULL or points to a readable `OpenAnonymizerOptions`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_new_with(
    options: *const OpenAnonymizerOptions,
) -> *mut OpenAnonymizerRedactor {
    // SAFETY: the caller passes NULL or a readable options struct.
    let options = unsafe { options.as_ref() }.copied().unwrap_or_else(|| openanonymizer_options_default());
    new_redactor(&options)
}

fn new_redactor(options: &OpenAnonymizerOptions) -> *mut OpenAnonymizerRedactor {
    let policy = match options.limit_policy {
        OPENANONYMIZER_LIMIT_MASK => engine::LimitPolicy::Mask,
        OPENANONYMIZER_LIMIT_REFUSE => engine::LimitPolicy::Refuse,
        OPENANONYMIZER_LIMIT_REPORT => engine::LimitPolicy::Report,
        _ => return std::ptr::null_mut(),
    };
    new_handle(|| engine::Redactor::builder().max_input_bytes(options.max_input_bytes).on_limit(policy).build())
}

/// A handle holding the redactor `build` returns, or NULL when it panics.
fn new_handle(build: impl FnOnce() -> engine::Redactor) -> *mut OpenAnonymizerRedactor {
    quiet_panics();
    catch_unwind(AssertUnwindSafe(|| Box::into_raw(Box::new(OpenAnonymizerRedactor { inner: build() }))))
        .unwrap_or(std::ptr::null_mut())
}

/// A new redactor with the options of `r` and keyed placeholders: each placeholder becomes `<TYPE_hex>`, the first
/// `length` hex digits of HMAC-SHA256(key, type + "\x1f" + value), the same in every call and process that uses the
/// key. `key` is `key_len` bytes (any bytes, at least one); `length` is 8 to 16, or 0 for the default (12). Returns
/// NULL when `r` or `key` is NULL, `key_len` is 0 or exceeds `PTRDIFF_MAX`, `length` is out of range, or on an
/// internal error. `r` is unchanged and stays the caller's; free the new redactor with
/// `openanonymizer_redactor_free`. The key is not kept: the caller may wipe it after the call.
///
/// # Safety
/// `r` is NULL or a live redactor; `key` is NULL or points to `key_len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_with_placeholder_key(
    r: *const OpenAnonymizerRedactor,
    key: *const u8,
    key_len: usize,
    length: usize,
) -> *mut OpenAnonymizerRedactor {
    let length = if length == 0 { engine::DEFAULT_PLACEHOLDER_LENGTH } else { length };
    if r.is_null() || key.is_null() || key_len == 0 || key_len > isize::MAX as usize {
        return std::ptr::null_mut();
    }
    if !engine::PLACEHOLDER_LENGTHS.contains(&length) {
        return std::ptr::null_mut();
    }
    // SAFETY: the caller guarantees a live redactor at `r` and `key_len` (<= isize::MAX) readable bytes at `key`.
    let (r, key) = unsafe { (&*r, std::slice::from_raw_parts(key, key_len)) };
    new_handle(|| r.inner.to_builder().placeholder_key(key).placeholder_length(length).build())
}

/// A new redactor with the options of `r` in `mode` (`OPENANONYMIZER_MODE_*`). In Full mode the
/// judge model is the directory `judge_model` (a NUL-terminated UTF-8 path holding `tokenizer.json` and
/// `model_int8.onnx`), or with NULL the one in the environment variable `OPENANONYMIZER_JUDGE_DIR`, else the
/// published model in the local cache, downloaded first when it is not there (see
/// `openanonymizer_download_model`); it runs on
/// `judge_threads` threads (0: the cores, at most 8) and loads on the first text that needs it, with Microsoft's
/// ONNX Runtime library from the environment variable `ORT_DYLIB_PATH`, else the model directory, else the system's
/// library search path. Fast mode ignores all of them. Returns NULL on error; when `status` is not NULL it receives `OPENANONYMIZER_OK` or the error:
/// `OPENANONYMIZER_ERR_NULL_ARG` (`r` is NULL), `OPENANONYMIZER_ERR_INVALID_MODE`, `OPENANONYMIZER_ERR_INVALID_UTF8`
/// (`judge_model`), `OPENANONYMIZER_ERR_JUDGE_MODEL`, `OPENANONYMIZER_ERR_MODEL_DOWNLOAD` or
/// `OPENANONYMIZER_ERR_INTERNAL`. `r` is unchanged and stays the
/// caller's; free the new redactor with `openanonymizer_redactor_free`.
///
/// # Safety
/// `r` is NULL or a live redactor; `judge_model` is NULL or a NUL-terminated string; `status` is NULL or points to
/// a writable `int32_t`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_with_mode(
    r: *const OpenAnonymizerRedactor,
    mode: i32,
    judge_model: *const c_char,
    judge_threads: usize,
    status: *mut i32,
) -> *mut OpenAnonymizerRedactor {
    // SAFETY: forwarded from the caller's guarantees.
    let (out, code) = match unsafe { with_mode(r, mode, judge_model, judge_threads) } {
        Ok(p) => (p, OPENANONYMIZER_OK),
        Err(code) => (std::ptr::null_mut(), code),
    };
    if !status.is_null() {
        // SAFETY: the caller passes NULL or a writable int32_t.
        unsafe { status.write(code) };
    }
    out
}

/// # Safety
/// As [`openanonymizer_redactor_with_mode`].
unsafe fn with_mode(
    r: *const OpenAnonymizerRedactor,
    mode: i32,
    judge_model: *const c_char,
    judge_threads: usize,
) -> Result<*mut OpenAnonymizerRedactor, i32> {
    if r.is_null() {
        return Err(OPENANONYMIZER_ERR_NULL_ARG);
    }
    let mode = match mode {
        OPENANONYMIZER_MODE_FAST => engine::Mode::Fast,
        OPENANONYMIZER_MODE_FULL => engine::Mode::Full,
        _ => return Err(OPENANONYMIZER_ERR_INVALID_MODE),
    };
    let dir = if judge_model.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        let s = unsafe { CStr::from_ptr(judge_model) }.to_str().map_err(|_| OPENANONYMIZER_ERR_INVALID_UTF8)?;
        Some(s.to_owned())
    };
    // SAFETY: the caller guarantees a live redactor at `r`.
    let r = unsafe { &*r };
    quiet_panics();
    let built = catch_unwind(AssertUnwindSafe(|| {
        let mut b = r.inner.to_builder().mode(mode);
        if let Some(dir) = dir {
            b = b.judge_model(dir);
        }
        if judge_threads > 0 {
            b = b.judge_threads(judge_threads);
        }
        b.try_build()
    }))
    .map_err(|_| OPENANONYMIZER_ERR_INTERNAL)?;
    let inner = built.map_err(|e| status_of(&e))?;
    Ok(Box::into_raw(Box::new(OpenAnonymizerRedactor { inner })))
}

/// A new redactor with the options of `r` and the person finders set: `names` finds people's names (`PERSON`; on in
/// `openanonymizer_redactor_new`), `quasi` the quasi-identifiers (`QUASI_*`) and `special` the special categories
/// (`SPECIAL_*`) of labelled fields in a text that names a person (both off by default). Returns NULL when `r` is
/// NULL or on an internal error. `r` is unchanged and stays the caller's; free the new redactor with
/// `openanonymizer_redactor_free`.
///
/// # Safety
/// `r` is NULL or a live redactor.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_with_categories(
    r: *const OpenAnonymizerRedactor,
    names: bool,
    quasi: bool,
    special: bool,
) -> *mut OpenAnonymizerRedactor {
    // SAFETY: the caller passes NULL or a live redactor.
    let Some(r) = (unsafe { r.as_ref() }) else { return std::ptr::null_mut() };
    new_handle(|| r.inner.to_builder().names(names).quasi(quasi).special(special).build())
}

/// A new redactor with the options of `r` and what a match is replaced by: `replace` is an
/// `OPENANONYMIZER_REPLACE_*` constant and `profile` an `OPENANONYMIZER_SURROGATE_*` constant (used by surrogates).
/// Keyed placeholders and surrogates use the key of `r` (`openanonymizer_redactor_with_placeholder_key`); without
/// one, surrogates take a random key per call. Returns NULL on error; when `status` is not NULL it receives
/// `OPENANONYMIZER_OK` or the error: `OPENANONYMIZER_ERR_NULL_ARG` (`r` is NULL),
/// `OPENANONYMIZER_ERR_INVALID_OPTION` (an unknown constant, or keyed placeholders without a key) or
/// `OPENANONYMIZER_ERR_INTERNAL`. `r` is unchanged and stays the caller's; free the new redactor with
/// `openanonymizer_redactor_free`.
///
/// # Safety
/// `r` is NULL or a live redactor; `status` is NULL or points to a writable `int32_t`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_with_replace(
    r: *const OpenAnonymizerRedactor,
    replace: i32,
    profile: i32,
    status: *mut i32,
) -> *mut OpenAnonymizerRedactor {
    // SAFETY: the caller passes NULL or a live redactor.
    let (out, code) = match with_replace(unsafe { r.as_ref() }, replace, profile) {
        Ok(p) => (p, OPENANONYMIZER_OK),
        Err(code) => (std::ptr::null_mut(), code),
    };
    if !status.is_null() {
        // SAFETY: the caller passes NULL or a writable int32_t.
        unsafe { status.write(code) };
    }
    out
}

fn with_replace(
    r: Option<&OpenAnonymizerRedactor>,
    replace: i32,
    profile: i32,
) -> Result<*mut OpenAnonymizerRedactor, i32> {
    let r = r.ok_or(OPENANONYMIZER_ERR_NULL_ARG)?;
    let replace = match replace {
        OPENANONYMIZER_REPLACE_PLACEHOLDER => engine::Replace::Placeholder,
        OPENANONYMIZER_REPLACE_KEYED => engine::Replace::Keyed,
        OPENANONYMIZER_REPLACE_SURROGATE => engine::Replace::Surrogate,
        _ => return Err(OPENANONYMIZER_ERR_INVALID_OPTION),
    };
    let profile = match profile {
        OPENANONYMIZER_SURROGATE_INVALID => engine::SurrogateProfile::Invalid,
        OPENANONYMIZER_SURROGATE_VALID => engine::SurrogateProfile::Valid,
        _ => return Err(OPENANONYMIZER_ERR_INVALID_OPTION),
    };
    quiet_panics();
    let built =
        catch_unwind(AssertUnwindSafe(|| r.inner.to_builder().replace(replace).surrogate_profile(profile).try_build()))
            .map_err(|_| OPENANONYMIZER_ERR_INTERNAL)?;
    let inner = built.map_err(|e| status_of(&e))?;
    Ok(Box::into_raw(Box::new(OpenAnonymizerRedactor { inner })))
}

/// A new redactor with the options of `r` and the name tagger setting `names_model`
/// (`OPENANONYMIZER_NAMES_MODEL_*`): whether Full mode runs the judge model's name tagger, which finds
/// people's names in running text (the JSON gives a person's given and family names as `"parts"`). Returns NULL
/// when `r` is NULL, `names_model` is not one of the constants, or on an internal error. `r` is unchanged and stays
/// the caller's; free the new redactor with `openanonymizer_redactor_free`.
///
/// # Safety
/// `r` is NULL or a live redactor.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_with_names_model(
    r: *const OpenAnonymizerRedactor,
    names_model: i32,
) -> *mut OpenAnonymizerRedactor {
    // SAFETY: the caller passes NULL or a live redactor.
    let Some(r) = (unsafe { r.as_ref() }) else { return std::ptr::null_mut() };
    let setting = match names_model {
        OPENANONYMIZER_NAMES_MODEL_AUTO => engine::NamesModel::Auto,
        OPENANONYMIZER_NAMES_MODEL_ALWAYS => engine::NamesModel::Always,
        OPENANONYMIZER_NAMES_MODEL_OFF => engine::NamesModel::Off,
        _ => return std::ptr::null_mut(),
    };
    new_handle(|| r.inner.to_builder().names_model(setting).build())
}

/// Report a panic by its location only, so no input text reaches the host's stderr (installed once; it covers
/// this library's own panics, not the host's).
fn quiet_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| eprintln!("openanonymizer: internal error at {:?}", info.location())));
    });
}

/// The status code of an engine error.
fn status_of(e: &engine::Error) -> i32 {
    match e {
        engine::Error::InputTooLarge { .. } => OPENANONYMIZER_ERR_INPUT_TOO_LARGE,
        engine::Error::Incomplete => OPENANONYMIZER_ERR_INCOMPLETE,
        engine::Error::Request { .. } => OPENANONYMIZER_ERR_INVALID_REQUEST,
        engine::Error::JudgeModel { .. } => OPENANONYMIZER_ERR_JUDGE_MODEL,
        engine::Error::Judge { .. } => OPENANONYMIZER_ERR_JUDGE,
        engine::Error::InvalidMode { .. } => OPENANONYMIZER_ERR_INVALID_MODE,
        engine::Error::ModelDownload { .. } => OPENANONYMIZER_ERR_MODEL_DOWNLOAD,
        engine::Error::InvalidOption { .. } => OPENANONYMIZER_ERR_INVALID_OPTION,
        engine::Error::NoRandom => OPENANONYMIZER_ERR_NO_RANDOM,
        _ => OPENANONYMIZER_ERR_INTERNAL,
    }
}

/// Download the published judge model of Full mode into the cache, unless the cache already holds it
/// (checked by SHA-256), and return its directory: `<root>/judge/<revision>/`, where `<root>` is `cache_dir` (a
/// NUL-terminated UTF-8 path), or with NULL the environment variable `OPENANONYMIZER_CACHE_DIR`, else
/// `openanonymizer` in the platform's cache directory. `OPENANONYMIZER_OFFLINE=1` allows the cache alone. Returns
/// the directory (free it with `openanonymizer_string_free`), or NULL on error; when `status` is not NULL it receives
/// `OPENANONYMIZER_OK` or the error: `OPENANONYMIZER_ERR_INVALID_UTF8` (`cache_dir`, or a directory that is not
/// UTF-8), `OPENANONYMIZER_ERR_MODEL_DOWNLOAD`, `OPENANONYMIZER_ERR_JUDGE_MODEL` (offline without the model in the
/// cache) or `OPENANONYMIZER_ERR_INTERNAL`.
///
/// # Safety
/// `cache_dir` is NULL or a NUL-terminated string; `status` is NULL or points to a writable `int32_t`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_download_model(cache_dir: *const c_char, status: *mut i32) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    let (out, code) = match unsafe { download_model(cache_dir) } {
        Ok(p) => (p, OPENANONYMIZER_OK),
        Err(code) => (std::ptr::null_mut(), code),
    };
    if !status.is_null() {
        // SAFETY: the caller passes NULL or a writable int32_t.
        unsafe { status.write(code) };
    }
    out
}

/// # Safety
/// As [`openanonymizer_download_model`].
unsafe fn download_model(cache_dir: *const c_char) -> Result<*mut c_char, i32> {
    let cache_dir = if cache_dir.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        let s = unsafe { CStr::from_ptr(cache_dir) }.to_str().map_err(|_| OPENANONYMIZER_ERR_INVALID_UTF8)?;
        Some(std::path::PathBuf::from(s))
    };
    quiet_panics();
    let dir = catch_unwind(AssertUnwindSafe(|| engine::download_model(cache_dir.as_deref())))
        .map_err(|_| OPENANONYMIZER_ERR_INTERNAL)?
        .map_err(|e| status_of(&e))?;
    let dir = dir.into_os_string().into_string().map_err(|_| OPENANONYMIZER_ERR_INVALID_UTF8)?;
    CString::new(dir).map(CString::into_raw).map_err(|_| OPENANONYMIZER_ERR_INTERNAL)
}

/// Free a redactor (NULL is ignored).
///
/// # Safety
/// `r` must be a redactor returned by this library and must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redactor_free(r: *mut OpenAnonymizerRedactor) {
    if !r.is_null() {
        // SAFETY: the caller passes a pointer from Box::into_raw that is not used again.
        drop(unsafe { Box::from_raw(r) });
    }
}

/// Redact `len` bytes of UTF-8 at `text`. Returns the engine's JSON result (NUL-terminated; free it with
/// `openanonymizer_string_free`), or NULL on error. When `status` is not NULL it receives `OPENANONYMIZER_OK` or the
/// error: `OPENANONYMIZER_ERR_NULL_ARG` (`r` or `text` is NULL, or `len` exceeds `PTRDIFF_MAX`),
/// `OPENANONYMIZER_ERR_INPUT_TOO_LARGE` (checked before the UTF-8), `OPENANONYMIZER_ERR_INVALID_UTF8`,
/// `OPENANONYMIZER_ERR_INCOMPLETE`, `OPENANONYMIZER_ERR_JUDGE` (Full mode) or
/// `OPENANONYMIZER_ERR_INTERNAL`. The JSON says `"complete": false` when the scan stopped early at a rule's step
/// limit and the policy masked the text or reported what was found.
///
/// # Safety
/// `r` is a live redactor; `text` points to `len` readable bytes, with `len <= PTRDIFF_MAX`; `status` is NULL or
/// points to a writable `int32_t`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redact_json(
    r: *const OpenAnonymizerRedactor,
    text: *const c_char,
    len: usize,
    status: *mut i32,
) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    unsafe { call(r, text, len, status, |r, s| r.redact_text_json(s).map_err(|e| status_of(&e))) }
}

/// Redact the chat request in `len` bytes of UTF-8 at `request`: a JSON array of messages
/// (`{"role": ..., "content": ...}`, string content or an array of content parts). Returns the engine's JSON result
/// `{"messages", "findings", "placeholders", "texts", "complete"}` (NUL-terminated; free it with
/// `openanonymizer_string_free`), or NULL on error. When `status` is not NULL it receives `OPENANONYMIZER_OK` or the
/// error: as `openanonymizer_redact_json` (the size limit applies to the whole request), plus
/// `OPENANONYMIZER_ERR_INVALID_REQUEST` when the request is not a JSON array of message objects.
///
/// # Safety
/// As [`openanonymizer_redact_json`], with `request` and `len` in place of `text` and `len`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redact_messages_json(
    r: *const OpenAnonymizerRedactor,
    request: *const c_char,
    len: usize,
    status: *mut i32,
) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    unsafe { call(r, request, len, status, |r, s| r.redact_messages_json(s).map_err(|e| status_of(&e))) }
}

/// Redact `len` bytes of UTF-8 at `text` for release: returns the values-free JSON result (offsets into the
/// redacted text), and stores in `*mapping` the JSON mapping from each replacement to its original value, to be
/// kept apart from it. Free both with `openanonymizer_string_free`. Returns NULL on error (and leaves `*mapping`
/// NULL); `status` as for `openanonymizer_redact_json`, plus `OPENANONYMIZER_ERR_NULL_ARG` when `mapping` is NULL
/// and `OPENANONYMIZER_ERR_NO_RANDOM` for surrogates without a key or a random source.
///
/// # Safety
/// As [`openanonymizer_redact_json`]; `mapping` points to a writable `char *`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_redact_release_json(
    r: *const OpenAnonymizerRedactor,
    text: *const c_char,
    len: usize,
    mapping: *mut *mut c_char,
    status: *mut i32,
) -> *mut c_char {
    if mapping.is_null() {
        if !status.is_null() {
            // SAFETY: the caller passes NULL or a writable int32_t.
            unsafe { status.write(OPENANONYMIZER_ERR_NULL_ARG) };
        }
        return std::ptr::null_mut();
    }
    // SAFETY: the caller passes a writable `char *`.
    unsafe { mapping.write(std::ptr::null_mut()) };
    let mut table = None;
    // SAFETY: forwarded from the caller's guarantees.
    let release = unsafe {
        call(r, text, len, status, |r, s| {
            let mut m = engine::Mapping::new();
            let release = r.redact_release_json(s, &mut m).map_err(|e| status_of(&e))?;
            table = Some(CString::new(m.to_json()).map_err(|_| OPENANONYMIZER_ERR_INTERNAL)?);
            Ok(release)
        })
    };
    if !release.is_null() {
        if let Some(t) = table {
            // SAFETY: the caller passes a writable `char *`.
            unsafe { mapping.write(t.into_raw()) };
        }
    }
    release
}

/// The values-free run manifest of `len` bytes of UTF-8 at `results`: a JSON array of this redactor's JSON results
/// (of `openanonymizer_redact_json`, the release of `openanonymizer_redact_release_json` or
/// `openanonymizer_redact_messages_json`). Returns the manifest (free it with `openanonymizer_string_free`), or NULL
/// on error; `status` as for `openanonymizer_redact_json`, but with no size limit (a manifest of many results may
/// be larger than any one input), and `OPENANONYMIZER_ERR_INVALID_REQUEST` when `results` is not such an array.
///
/// # Safety
/// As [`openanonymizer_redact_json`], with `results` and `len` in place of `text` and `len`.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_manifest_json(
    r: *const OpenAnonymizerRedactor,
    results: *const c_char,
    len: usize,
    status: *mut i32,
) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    unsafe {
        call_within(Limit::None, r, results, len, status, |r, s| {
            let list: Vec<serde_json::Value> =
                serde_json::from_str(s).map_err(|_| OPENANONYMIZER_ERR_INVALID_REQUEST)?;
            let list: Vec<String> = list.iter().map(serde_json::Value::to_string).collect();
            r.manifest_json(&list).map_err(|e| status_of(&e))
        })
    }
}

/// The input sizes a call accepts.
#[derive(Clone, Copy)]
enum Limit {
    /// Up to the redactor's `max_input_bytes`.
    Input,
    /// Any size.
    None,
}

/// Run `f` on the redactor and the UTF-8 input, up to the redactor's input limit, and report its result as a C
/// string and a status code.
///
/// # Safety
/// As [`openanonymizer_redact_json`].
unsafe fn call(
    r: *const OpenAnonymizerRedactor,
    text: *const c_char,
    len: usize,
    status: *mut i32,
    f: impl FnOnce(&engine::Redactor, &str) -> Result<String, i32>,
) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    unsafe { call_within(Limit::Input, r, text, len, status, f) }
}

/// [`call`] with the input sizes of `limit`.
///
/// # Safety
/// As [`openanonymizer_redact_json`].
unsafe fn call_within(
    limit: Limit,
    r: *const OpenAnonymizerRedactor,
    text: *const c_char,
    len: usize,
    status: *mut i32,
    f: impl FnOnce(&engine::Redactor, &str) -> Result<String, i32>,
) -> *mut c_char {
    // SAFETY: forwarded from the caller's guarantees.
    let (out, code) = match unsafe { run(limit, r, text, len, f) } {
        Ok(p) => (p, OPENANONYMIZER_OK),
        Err(code) => (std::ptr::null_mut(), code),
    };
    if !status.is_null() {
        // SAFETY: the caller passes NULL or a writable int32_t.
        unsafe { status.write(code) };
    }
    out
}

/// # Safety
/// As [`openanonymizer_redact_json`].
unsafe fn run(
    limit: Limit,
    r: *const OpenAnonymizerRedactor,
    text: *const c_char,
    len: usize,
    f: impl FnOnce(&engine::Redactor, &str) -> Result<String, i32>,
) -> Result<*mut c_char, i32> {
    if r.is_null() || text.is_null() || len > isize::MAX as usize {
        return Err(OPENANONYMIZER_ERR_NULL_ARG);
    }
    // SAFETY: the caller guarantees a live redactor at `r`.
    let r = unsafe { &*r };
    // an oversized input fails before any work, UTF-8 validation included
    if matches!(limit, Limit::Input) && len > r.inner.max_input_bytes() {
        return Err(OPENANONYMIZER_ERR_INPUT_TOO_LARGE);
    }
    // SAFETY: the caller guarantees `len` (<= isize::MAX) readable bytes at `text`.
    let bytes = unsafe { std::slice::from_raw_parts(text.cast::<u8>(), len) };
    let s = std::str::from_utf8(bytes).map_err(|_| OPENANONYMIZER_ERR_INVALID_UTF8)?;
    let json = catch_unwind(AssertUnwindSafe(|| f(&r.inner, s))).map_err(|_| OPENANONYMIZER_ERR_INTERNAL)??;
    // serde_json escapes U+0000, so the JSON never holds a NUL byte
    CString::new(json).map(CString::into_raw).map_err(|_| OPENANONYMIZER_ERR_INTERNAL)
}

/// Free a string returned by this library (NULL is ignored).
///
/// # Safety
/// `s` must come from this library and must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn openanonymizer_string_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: the caller passes a pointer from CString::into_raw that is not used again.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// The library version (a static string; do not free it).
#[no_mangle]
pub extern "C" fn openanonymizer_version() -> *const c_char {
    static VERSION: &CStr = match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
        Ok(v) => v,
        Err(_) => panic!("version contains a NUL byte"),
    };
    VERSION.as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"a synthetic placeholder key";

    /// The JSON of `openanonymizer_redact_json` on `text`, or its status.
    #[test]
    fn the_names_model_reaches_the_engine() {
        let base = openanonymizer_redactor_new();
        // SAFETY: `base` is live; every handle made here is checked for NULL before it is read, and freed once.
        unsafe {
            assert_eq!((*base).inner.names_model(), engine::NamesModel::Auto, "the default");
            for (c, want) in [
                (OPENANONYMIZER_NAMES_MODEL_OFF, engine::NamesModel::Off),
                (OPENANONYMIZER_NAMES_MODEL_AUTO, engine::NamesModel::Auto),
                (OPENANONYMIZER_NAMES_MODEL_ALWAYS, engine::NamesModel::Always),
            ] {
                let r = openanonymizer_redactor_with_names_model(base, c);
                assert!(!r.is_null());
                assert_eq!((*r).inner.names_model(), want);
                openanonymizer_redactor_free(r);
            }
            for bad in [3, 99, -1] {
                assert!(openanonymizer_redactor_with_names_model(base, bad).is_null(), "{bad}");
            }
            assert!(openanonymizer_redactor_with_names_model(std::ptr::null(), 1).is_null());
            let quasi = openanonymizer_redactor_with_categories(base, true, true, false);
            assert!(!quasi.is_null() && (*quasi).inner.quasi() && !(*base).inner.quasi());
            let both = openanonymizer_redactor_with_names_model(quasi, OPENANONYMIZER_NAMES_MODEL_OFF);
            assert!((*both).inner.quasi(), "the names model keeps the categories");
            assert_eq!((*both).inner.names_model(), engine::NamesModel::Off);
            let off = openanonymizer_redactor_with_categories(both, true, false, false);
            assert_eq!(((*off).inner.quasi(), (*off).inner.names_model()), (false, engine::NamesModel::Off));
            for r in [off, both, quasi, base] {
                openanonymizer_redactor_free(r);
            }
        }
    }

    fn redact(r: *const OpenAnonymizerRedactor, text: &str) -> Result<String, i32> {
        let mut status = -1;
        // SAFETY: `r` is live and `text` is `text.len()` readable bytes.
        let out = unsafe { openanonymizer_redact_json(r, text.as_ptr().cast(), text.len(), &raw mut status) };
        if out.is_null() {
            return Err(status);
        }
        // SAFETY: a non-NULL result is a NUL-terminated string from this library, freed once.
        let json = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_owned();
        unsafe { openanonymizer_string_free(out) };
        Ok(json)
    }

    fn keyed(r: *const OpenAnonymizerRedactor, key: &[u8], length: usize) -> *mut OpenAnonymizerRedactor {
        // SAFETY: `key` is `key.len()` readable bytes.
        unsafe { openanonymizer_redactor_with_placeholder_key(r, key.as_ptr(), key.len(), length) }
    }

    #[test]
    fn a_keyed_redactor_gives_the_engine_keyed_placeholders() {
        let base = openanonymizer_redactor_new();
        let k = keyed(base, KEY, 0);
        assert!(!k.is_null());
        let want = engine::Redactor::builder().placeholder_key(KEY).build().redact_text_json("DNI 48213067F");
        assert_eq!(redact(k, "DNI 48213067F").ok(), want.ok());
        let short = keyed(base, KEY, 8);
        let want = engine::Redactor::builder().placeholder_key(KEY).placeholder_length(8).build();
        assert_eq!(redact(short, "DNI 48213067F").ok(), want.redact_text_json("DNI 48213067F").ok());
        assert!(redact(base, "DNI 48213067F").unwrap().contains("<ES_DNI_1>"), "the base redactor is unchanged");
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(short);
            openanonymizer_redactor_free(k);
            openanonymizer_redactor_free(base);
        }
    }

    #[test]
    fn a_keyed_redactor_keeps_the_options_of_its_base() {
        let o = OpenAnonymizerOptions { max_input_bytes: 8, ..openanonymizer_options_default() };
        // SAFETY: `o` is a readable options struct.
        let base = unsafe { openanonymizer_redactor_new_with(&raw const o) };
        let k = keyed(base, KEY, 12);
        assert_eq!(redact(k, "DNI 48213067F"), Err(OPENANONYMIZER_ERR_INPUT_TOO_LARGE));
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(k);
            openanonymizer_redactor_free(base);
        }
    }

    /// `openanonymizer_redactor_with_mode` on `r`, and its status.
    fn with_mode(
        r: *const OpenAnonymizerRedactor,
        mode: i32,
        dir: Option<&CStr>,
    ) -> (*mut OpenAnonymizerRedactor, i32) {
        let mut status = -1;
        let dir = dir.map_or(std::ptr::null(), CStr::as_ptr);
        // SAFETY: `dir` is NULL or NUL-terminated, `status` is writable.
        let out = unsafe { openanonymizer_redactor_with_mode(r, mode, dir, 0, &raw mut status) };
        (out, status)
    }

    #[test]
    fn a_judge_mode_needs_its_model() {
        let base = openanonymizer_redactor_new();
        let (p, status) = with_mode(base, OPENANONYMIZER_MODE_FAST, None);
        assert!(!p.is_null() && status == OPENANONYMIZER_OK);
        assert!(redact(p, "DNI 48213067F").unwrap().contains("<ES_DNI_1>"));
        let missing = c"/nonexistent/judge/model";
        assert_eq!(
            with_mode(base, OPENANONYMIZER_MODE_FULL, Some(missing)),
            (std::ptr::null_mut(), OPENANONYMIZER_ERR_JUDGE_MODEL)
        );
        for retired in [1, 3] {
            assert_eq!(with_mode(base, retired, None), (std::ptr::null_mut(), OPENANONYMIZER_ERR_INVALID_MODE));
        }
        assert_eq!(
            with_mode(std::ptr::null(), OPENANONYMIZER_MODE_FAST, None),
            (std::ptr::null_mut(), OPENANONYMIZER_ERR_NULL_ARG)
        );
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(p);
            openanonymizer_redactor_free(base);
        }
    }

    #[test]
    fn a_download_that_cannot_write_the_cache_is_a_download_error() {
        let file = std::env::temp_dir().join(format!("openanonymizer-c-cache-{}", std::process::id()));
        std::fs::write(&file, b"a file, not a directory").unwrap();
        let below = CString::new(file.join("cache").to_str().unwrap()).unwrap();
        let mut status = -1;
        // SAFETY: `below` is NUL-terminated and `status` writable.
        let out = unsafe { openanonymizer_download_model(below.as_ptr(), &raw mut status) };
        assert!(out.is_null());
        assert_eq!(status, OPENANONYMIZER_ERR_MODEL_DOWNLOAD);
        let not_utf8 = c"\xff";
        // SAFETY: as above.
        let out = unsafe { openanonymizer_download_model(not_utf8.as_ptr(), &raw mut status) };
        assert!(out.is_null());
        assert_eq!(status, OPENANONYMIZER_ERR_INVALID_UTF8);
        assert_eq!(
            status_of(&engine::Error::ModelDownload { message: String::new() }),
            OPENANONYMIZER_ERR_MODEL_DOWNLOAD
        );
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn bad_arguments_give_null() {
        let base = openanonymizer_redactor_new();
        assert!(keyed(std::ptr::null(), KEY, 0).is_null(), "no redactor");
        // SAFETY: NULL key pointers are checked before any read.
        assert!(unsafe { openanonymizer_redactor_with_placeholder_key(base, std::ptr::null(), 4, 0) }.is_null());
        assert!(keyed(base, b"", 0).is_null(), "an empty key");
        for length in [1, 7, 17, 64] {
            assert!(keyed(base, KEY, length).is_null(), "length {length}");
        }
        for length in 8..=16 {
            let k = keyed(base, KEY, length);
            assert!(!k.is_null(), "length {length}");
            // SAFETY: `k` came from this library and is freed once.
            unsafe { openanonymizer_redactor_free(k) };
        }
        // SAFETY: `base` came from this library and is freed once.
        unsafe { openanonymizer_redactor_free(base) };
    }

    fn surrogate(r: *const OpenAnonymizerRedactor, replace: i32, profile: i32) -> (*mut OpenAnonymizerRedactor, i32) {
        let mut status = -1;
        // SAFETY: `r` is NULL or live, `status` is writable.
        let out = unsafe { openanonymizer_redactor_with_replace(r, replace, profile, &raw mut status) };
        (out, status)
    }

    #[test]
    fn a_replace_handle_gives_the_engine_surrogates() {
        let base = openanonymizer_redactor_new();
        let k = keyed(base, KEY, 0);
        let (s, status) = surrogate(k, OPENANONYMIZER_REPLACE_SURROGATE, OPENANONYMIZER_SURROGATE_VALID);
        assert_eq!(status, OPENANONYMIZER_OK);
        let want = engine::Redactor::builder()
            .placeholder_key(KEY)
            .replace(engine::Replace::Surrogate)
            .surrogate_profile(engine::SurrogateProfile::Valid)
            .build()
            .redact_text_json("DNI 48213067F");
        assert_eq!(redact(s, "DNI 48213067F").ok(), want.ok());
        assert_eq!(
            surrogate(base, OPENANONYMIZER_REPLACE_KEYED, 0),
            (std::ptr::null_mut(), OPENANONYMIZER_ERR_INVALID_OPTION)
        );
        assert_eq!(surrogate(base, 3, 0), (std::ptr::null_mut(), OPENANONYMIZER_ERR_INVALID_OPTION));
        assert_eq!(surrogate(base, 2, 2), (std::ptr::null_mut(), OPENANONYMIZER_ERR_INVALID_OPTION));
        assert_eq!(surrogate(std::ptr::null(), 2, 0), (std::ptr::null_mut(), OPENANONYMIZER_ERR_NULL_ARG));
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(s);
            openanonymizer_redactor_free(k);
            openanonymizer_redactor_free(base);
        }
    }

    #[test]
    fn a_release_comes_with_its_mapping_apart_and_a_manifest() {
        let base = openanonymizer_redactor_new();
        let (s, _) = surrogate(base, OPENANONYMIZER_REPLACE_SURROGATE, OPENANONYMIZER_SURROGATE_INVALID);
        let text = "DNI 48213067F";
        let (mut mapping, mut status) = (std::ptr::null_mut(), -1);
        // SAFETY: `s` is live, `text` readable, `mapping` and `status` writable.
        let release = unsafe {
            openanonymizer_redact_release_json(s, text.as_ptr().cast(), text.len(), &raw mut mapping, &raw mut status)
        };
        assert_eq!(status, OPENANONYMIZER_OK);
        assert!(!release.is_null() && !mapping.is_null());
        // SAFETY: both are NUL-terminated strings from this library.
        let (rel, map) =
            unsafe { (CStr::from_ptr(release).to_str().unwrap(), CStr::from_ptr(mapping).to_str().unwrap()) };
        assert!(!rel.contains("48213067F") && map.contains("48213067F"));
        let results = format!("[{rel}]");
        // SAFETY: `s` is live, `results` readable, `status` writable.
        let manifest =
            unsafe { openanonymizer_manifest_json(s, results.as_ptr().cast(), results.len(), &raw mut status) };
        assert!(!manifest.is_null(), "{status}");
        // SAFETY: a NUL-terminated string from this library.
        assert!(unsafe { CStr::from_ptr(manifest) }
            .to_str()
            .unwrap()
            .contains(r#""key":{"source":"random per mapping""#));
        let bad = "{}";
        // SAFETY: as above.
        let none = unsafe { openanonymizer_manifest_json(s, bad.as_ptr().cast(), bad.len(), &raw mut status) };
        assert!(none.is_null());
        assert_eq!(status, OPENANONYMIZER_ERR_INVALID_REQUEST);
        let small = engine::Redactor::builder().max_input_bytes(8).build();
        let small = Box::into_raw(Box::new(OpenAnonymizerRedactor { inner: small }));
        let many = format!("[{}]", [r#"{"text":"","matches":[],"complete":true}"#; 4].join(","));
        // SAFETY: `small` is live and `many` is readable for its length.
        let large = unsafe { openanonymizer_manifest_json(small, many.as_ptr().cast(), many.len(), &raw mut status) };
        assert!(!large.is_null(), "a manifest has no size limit: {status}");
        // SAFETY: as above; a NULL mapping pointer is checked first.
        let null = unsafe {
            openanonymizer_redact_release_json(
                s,
                text.as_ptr().cast(),
                text.len(),
                std::ptr::null_mut(),
                &raw mut status,
            )
        };
        assert!(null.is_null());
        assert_eq!(status, OPENANONYMIZER_ERR_NULL_ARG);
        // SAFETY: each pointer came from this library and is freed once.
        unsafe {
            openanonymizer_string_free(release);
            openanonymizer_string_free(mapping);
            openanonymizer_string_free(manifest);
            openanonymizer_string_free(large);
            openanonymizer_redactor_free(small);
            openanonymizer_redactor_free(s);
            openanonymizer_redactor_free(base);
        }
    }

    #[test]
    fn the_person_finders_are_options_of_a_new_handle() {
        let record = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
        let base = openanonymizer_redactor_new();
        // SAFETY: `base` is live; a NULL redactor is checked before any read.
        let (all, off, none) = unsafe {
            (
                openanonymizer_redactor_with_categories(base, true, true, true),
                openanonymizer_redactor_with_categories(base, false, false, false),
                openanonymizer_redactor_with_categories(std::ptr::null(), true, false, false),
            )
        };
        assert!(none.is_null());
        let want = engine::Redactor::builder().quasi(true).special(true).build().redact_text_json(record);
        assert_eq!(redact(all, record).ok(), want.ok());
        assert!(redact(all, record).unwrap().contains("QUASI_AGE"));
        assert!(!redact(off, record).unwrap().contains("PERSON"));
        assert!(redact(base, record).unwrap().contains("PERSON"), "the base redactor is unchanged");
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(off);
            openanonymizer_redactor_free(all);
            openanonymizer_redactor_free(base);
        }
    }

    #[test]
    fn the_organisation_finder_always_runs() {
        let company = "Talleres Pérez S.L. y Marta";
        let base = openanonymizer_redactor_new();
        // SAFETY: `base` is live.
        let none = unsafe { openanonymizer_redactor_with_categories(base, false, false, false) };
        assert!(redact(base, company).unwrap().contains("ORGANIZATION"));
        assert!(redact(none, company).unwrap().contains("ORGANIZATION"), "with every category off");
        // SAFETY: each handle came from this library and is freed once.
        unsafe {
            openanonymizer_redactor_free(none);
            openanonymizer_redactor_free(base);
        }
    }
}
