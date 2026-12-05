//! WebAssembly bindings (wasm-bindgen), published as the npm package `@openanonymizer/wasm`.
//!
//! Single-threaded (no rayon), and rules only: the judge model of full mode is not part of
//! the WebAssembly build. "Today" for the date-dependent checks is read from the JS clock (UTC) on every call,
//! unless `setToday` fixes it.
//!
//! Surrogates without a key take their random key from `crypto.getRandomValues`; where it is missing a call fails
//! (`NoRandomError`) instead of drawing surrogates from a fixed seed.
//!
//! Engine errors are thrown as JS `Error`s whose `name` tells them apart: `InputTooLargeError` for an input over
//! `maxInputBytes`, `IncompleteScanError` for a scan that stopped early under the `"refuse"` limit policy,
//! `NoRandomError` for surrogates without a key or a random source, `Error` for a malformed chat request.
use openanonymizer_core as engine;
use wasm_bindgen::prelude::*;

/// The JS error of an engine error.
fn js_error(e: &engine::Error) -> JsValue {
    let err = js_sys::Error::new(&e.to_string());
    match e {
        engine::Error::InputTooLarge { .. } => err.set_name("InputTooLargeError"),
        engine::Error::Incomplete => err.set_name("IncompleteScanError"),
        engine::Error::NoRandom => err.set_name("NoRandomError"),
        _ => {}
    }
    err.into()
}

/// A byte count from a JS number: a non-negative integer, saturated at `usize::MAX`. A JS number would otherwise
/// reach Rust through `ToUint32`, which turns -1 into 2^32 - 1 (no limit) and 2^32 + 5 into 5.
fn byte_count(n: f64) -> Result<usize, JsError> {
    if n.is_nan() || n < 0.0 || n.fract() != 0.0 {
        return Err(JsError::new(&format!("maxInputBytes must be a non-negative integer, got {n}")));
    }
    // a float-to-int cast saturates, and the checks above leave only integers
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "saturating on purpose")]
    let bytes = n as usize;
    Ok(bytes)
}

/// The bytes of a placeholder key: a string as UTF-8, or the bytes of a `Uint8Array`; None for `null` or
/// `undefined`.
fn placeholder_key(key: &JsValue) -> Result<Option<Vec<u8>>, JsError> {
    if key.is_null() || key.is_undefined() {
        return Ok(None);
    }
    let bytes = if let Some(s) = key.as_string() {
        s.into_bytes()
    } else if let Some(a) = key.dyn_ref::<js_sys::Uint8Array>() {
        a.to_vec()
    } else {
        return Err(JsError::new("placeholder key must be a string, a Uint8Array or null"));
    };
    if bytes.is_empty() {
        return Err(JsError::new("placeholder key must not be empty"));
    }
    Ok(Some(bytes))
}

/// A placeholder length: an integer in [`engine::PLACEHOLDER_LENGTHS`].
fn placeholder_length(n: f64) -> Result<usize, JsError> {
    let lengths = engine::PLACEHOLDER_LENGTHS;
    // a float-to-int cast drops the fraction and saturates: a fraction (or NaN) is refused first
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked against the range")]
    let digits = n as usize;
    if n.fract() != 0.0 || !lengths.contains(&digits) {
        return Err(JsError::new(&format!(
            "placeholder length must be an integer from {} to {}, got {n}",
            lengths.start(),
            lengths.end()
        )));
    }
    Ok(digits)
}

/// Today's date in UTC from the JS clock. A clock outside years 1 to 9999 (the range of the engine's dates) reads
/// as the nearest end of that range.
fn js_today() -> engine::Date {
    let d = js_sys::Date::new_0();
    let year = i32::try_from(d.get_utc_full_year()).unwrap_or(9999).clamp(1, 9999);
    engine::Date::new(year, d.get_utc_month() + 1, d.get_utc_date())
        .unwrap_or_else(|_| engine::Date::new(year, 12, 31).expect("December 31 exists in every year"))
}

/// Fill `buf` from `globalThis.crypto.getRandomValues`; false when the host has none or it fails.
fn js_random(buf: &mut [u8]) -> bool {
    let get = |target: &JsValue, name: &str| js_sys::Reflect::get(target, &JsValue::from_str(name)).ok();
    let Some(crypto) = get(&js_sys::global(), "crypto").filter(JsValue::is_object) else { return false };
    let Some(fill) = get(&crypto, "getRandomValues").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else {
        return false;
    };
    for chunk in buf.chunks_mut(65_536) {
        let Ok(len) = u32::try_from(chunk.len()) else { return false };
        let array = js_sys::Uint8Array::new_with_length(len);
        if fill.call1(&crypto, &array).is_err() {
            return false;
        }
        array.copy_to(chunk);
    }
    true
}

/// A redactor; one instance can serve every request. Only the setters change it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct Redactor {
    inner: engine::Redactor,
}

#[wasm_bindgen]
impl Redactor {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Redactor {
        Redactor { inner: engine::Redactor::builder().today_from(js_today).random_from(js_random).build() }
    }

    /// Fix the date used by the date-dependent checks (tests, reproducibility), instead of reading the JS clock on
    /// every call. Throws an `Error` when it is not a calendar date from 0001-01-01 to 9999-12-31; the redactor is
    /// then unchanged.
    ///
    /// # Errors
    /// An `Error` for a date that does not exist.
    #[wasm_bindgen(js_name = setToday)]
    pub fn set_today(&mut self, y: i32, m: u32, d: u32) -> Result<(), JsValue> {
        let date = engine::Date::new(y, m, d).map_err(|e| js_error(&e))?;
        self.inner = self.inner.to_builder().today(date).build();
        Ok(())
    }

    /// Read "today" from the JS clock on every call again (the default), after `setToday`.
    #[wasm_bindgen(js_name = useClock)]
    pub fn use_clock(&mut self) {
        self.inner = self.inner.to_builder().today_from(js_today).build();
    }

    /// Set the largest input a call accepts, in UTF-8 bytes (default 10 MiB); a larger one throws an
    /// `InputTooLargeError` before any work is done. A limit above 2^32 - 1 (the address space) turns the check off.
    ///
    /// # Errors
    /// An `Error` when `limit` is not a non-negative integer (a negative, fractional, infinite or NaN number); the
    /// redactor is then unchanged.
    #[wasm_bindgen(js_name = setMaxInputBytes)]
    pub fn set_max_input_bytes(&mut self, limit: f64) -> Result<(), JsError> {
        self.inner = self.inner.to_builder().max_input_bytes(byte_count(limit)?).build();
        Ok(())
    }

    /// Set what a call does when a rule reaches its step limit and the scan of a text stops early: `"mask"`
    /// (default: the whole text becomes `<UNSCANNED_n>`), `"refuse"` (throw an `IncompleteScanError`) or `"report"`
    /// (return what was found; the JSON says `"complete": false`).
    ///
    /// # Errors
    /// An `Error` for any other name.
    #[wasm_bindgen(js_name = setLimitPolicy)]
    pub fn set_limit_policy(&mut self, name: &str) -> Result<(), JsError> {
        let policy = engine::LimitPolicy::from_name(name)
            .ok_or_else(|| JsError::new(&format!("limit policy must be mask, refuse or report, got {name:?}")))?;
        self.inner = self.inner.to_builder().on_limit(policy).build();
        Ok(())
    }

    /// Name each placeholder `<TYPE_hex>` instead of `<TYPE_n>`: the first `placeholderLength` hex digits of
    /// HMAC-SHA256(key, type + "\x1f" + value), the same in every call and process that uses the key. `key` is a
    /// string (taken as UTF-8) or a `Uint8Array`; `null` or `undefined` numbers placeholders again (the default).
    ///
    /// # Errors
    /// An `Error` for an empty key or a value of another type; the redactor is then unchanged.
    #[wasm_bindgen(js_name = setPlaceholderKey)]
    pub fn set_placeholder_key(&mut self, key: &JsValue) -> Result<(), JsError> {
        let b = self.inner.to_builder();
        self.inner = match placeholder_key(key)? {
            Some(key) => b.placeholder_key(key),
            None => b.numbered_placeholders(),
        }
        .try_build()
        .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(())
    }

    /// Set the number of hex digits of a keyed placeholder, from 8 to 16 (default 12).
    ///
    /// # Errors
    /// An `Error` when `digits` is not an integer from 8 to 16; the redactor is then unchanged.
    #[wasm_bindgen(js_name = setPlaceholderLength)]
    pub fn set_placeholder_length(&mut self, digits: f64) -> Result<(), JsError> {
        self.inner = self.inner.to_builder().placeholder_length(placeholder_length(digits)?).build();
        Ok(())
    }

    /// Set the mode. Only `"fast"` (the rules alone, the default) runs in WebAssembly: `"full"` needs the
    /// judge model, which only the native builds (Python, Node, Go, C, the CLI) can load.
    ///
    /// # Errors
    /// An `Error` for any other mode; the redactor is then unchanged.
    #[wasm_bindgen(js_name = setMode)]
    pub fn set_mode(&mut self, mode: &str) -> Result<(), JsError> {
        let mode: engine::Mode = mode.parse().map_err(|e: engine::Error| JsError::new(&e.to_string()))?;
        if mode.judges() {
            return Err(JsError::new(&format!(
                "mode {mode:?} needs the judge model, which the WebAssembly build does not include: use mode \
                 \"fast\" here, or a native binding (Python, Node, Go, C) or the CLI"
            )));
        }
        self.inner = self.inner.to_builder().mode(mode).build();
        Ok(())
    }

    /// The mode: always `"fast"` in WebAssembly.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn mode(&self) -> String {
        self.inner.mode().as_str().to_owned()
    }

    /// Set what a match is replaced by: `"placeholder"` (numbered, the default), `"keyed"` (needs a placeholder
    /// key) or `"surrogate"` (a fake value of the same type, country and layout where a rule exists, else a
    /// placeholder). With a placeholder key the same value gets the same surrogate in every call; without, the key
    /// is random per call, from `crypto.getRandomValues`.
    ///
    /// # Errors
    /// An `Error` for any other name, or `"keyed"` without a placeholder key; the redactor is then unchanged.
    #[wasm_bindgen(js_name = setReplace)]
    pub fn set_replace(&mut self, name: &str) -> Result<(), JsError> {
        let replace = engine::Replace::from_name(name)
            .ok_or_else(|| JsError::new(&format!("replace must be placeholder, keyed or surrogate, got {name:?}")))?;
        self.inner = self.inner.to_builder().replace(replace).try_build().map_err(|e| JsError::new(&e.to_string()))?;
        Ok(())
    }

    /// Set how much a surrogate keeps: `"invalid"` (default: deliberately invalid values) or `"valid"` (valid
    /// values, which may be a real person's).
    ///
    /// # Errors
    /// An `Error` for any other name, the former names `"strict"` and `"utility"` included (its message names the
    /// new one); the redactor is then unchanged.
    #[wasm_bindgen(js_name = setSurrogateProfile)]
    pub fn set_surrogate_profile(&mut self, name: &str) -> Result<(), JsError> {
        let profile: engine::SurrogateProfile =
            name.parse().map_err(|e: engine::Error| JsError::new(&e.to_string()))?;
        self.inner = self.inner.to_builder().surrogate_profile(profile).build();
        Ok(())
    }

    /// What a match is replaced by: `"placeholder"`, `"keyed"` or `"surrogate"`.
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn replace(&self) -> String {
        self.inner.replace().as_str().to_owned()
    }

    /// The surrogate profile: `"invalid"` or `"valid"`.
    #[wasm_bindgen(getter, js_name = surrogateProfile)]
    #[must_use]
    pub fn surrogate_profile(&self) -> String {
        self.inner.surrogate_profile().as_str().to_owned()
    }

    /// Detect people's names (`PERSON`) from labelled fields, letters, chat speakers, e-mail display names and
    /// running text (default true).
    #[wasm_bindgen(js_name = setNames)]
    pub fn set_names(&mut self, on: bool) {
        self.inner = self.inner.to_builder().names(on).build();
    }

    /// Detect quasi-identifiers (`QUASI_*`: age, gender, nationality, occupation, place) in labelled fields of a
    /// text that names a person (default false).
    #[wasm_bindgen(js_name = setQuasi)]
    pub fn set_quasi(&mut self, on: bool) {
        self.inner = self.inner.to_builder().quasi(on).build();
    }

    /// Detect special categories (`SPECIAL_*`: health, religion, ethnicity, criminal record, politics, biometrics)
    /// in labelled fields of a text that names a person (default false).
    #[wasm_bindgen(js_name = setSpecial)]
    pub fn set_special(&mut self, on: bool) {
        self.inner = self.inner.to_builder().special(on).build();
    }

    /// Whether placeholders are keyed (`<TYPE_hex>`) rather than numbered.
    #[wasm_bindgen(getter, js_name = keyedPlaceholders)]
    #[must_use]
    pub fn keyed_placeholders(&self) -> bool {
        self.inner.keyed_placeholders()
    }

    /// The largest input a call accepts, in UTF-8 bytes.
    #[wasm_bindgen(getter, js_name = maxInputBytes)]
    #[must_use]
    pub fn max_input_bytes(&self) -> usize {
        self.inner.max_input_bytes()
    }

    /// `{"text": redacted, "matches": [...], "complete": bool}` (code-point and UTF-8 byte offsets). `complete` is
    /// false when a scan stopped early at a rule's step limit and the policy masked the text or reported what was
    /// found.
    ///
    /// # Errors
    /// An `InputTooLargeError` for an input over `maxInputBytes`, an `IncompleteScanError` when the policy is
    /// `"refuse"` and the scan stopped early.
    #[wasm_bindgen(js_name = redactTextJson)]
    pub fn redact_text_json(&self, text: &str) -> Result<String, JsValue> {
        self.inner.redact_text_json(text).map_err(|e| js_error(&e))
    }

    /// Redact a chat request (a JSON array of `{"role", "content"}` messages) with one placeholder mapping, finding
    /// values split across two consecutive user messages: `{"messages", "findings", "placeholders", "texts",
    /// "complete"}`.
    ///
    /// # Errors
    /// An `Error` when the request is not a JSON array of message objects, an `InputTooLargeError` when it is over
    /// `maxInputBytes`, an `IncompleteScanError` when the policy is `"refuse"` and the scan stopped early.
    #[wasm_bindgen(js_name = redactMessagesJson)]
    pub fn redact_messages_json(&self, request: &str) -> Result<String, JsValue> {
        self.inner.redact_messages_json(request).map_err(|e| js_error(&e))
    }

    /// `{release, mapping}`: the values-free JSON result of `text` (offsets into the redacted text) and, apart from
    /// it, the JSON mapping from each replacement to its original value. Store the mapping separately.
    ///
    /// # Errors
    /// As `redactTextJson`, plus a `NoRandomError` for surrogates without a key or a random source.
    #[wasm_bindgen(js_name = redactRelease)]
    pub fn redact_release(&self, text: &str) -> Result<js_sys::Object, JsValue> {
        let mut mapping = engine::Mapping::new();
        let release = self.inner.redact_release_json(text, &mut mapping).map_err(|e| js_error(&e))?;
        let out = js_sys::Object::new();
        js_sys::Reflect::set(&out, &"release".into(), &release.into())?;
        js_sys::Reflect::set(&out, &"mapping".into(), &mapping.to_json().into())?;
        Ok(out)
    }

    /// The values-free run manifest of `results`, JSON results of this redactor: options, key fingerprint,
    /// per-type counts and what the replacements keep.
    ///
    /// # Errors
    /// An `Error` for a string that is not such a result.
    #[wasm_bindgen]
    #[allow(clippy::needless_pass_by_value, reason = "wasm-bindgen hands a JS array over as an owned Vec")]
    pub fn manifest(&self, results: Vec<String>) -> Result<String, JsValue> {
        self.inner.manifest_json(&results).map_err(|e| js_error(&e))
    }

    /// Compile the pattern tables now instead of on first use.
    #[wasm_bindgen(js_name = warmUp)]
    pub fn warm_up(&self) {
        self.inner.warm_up();
    }
}

impl Default for Redactor {
    fn default() -> Self {
        Self::new()
    }
}

/// One-shot helper: a new `Redactor` per call (prefer one shared instance).
///
/// # Errors
/// As [`Redactor::redact_text_json`].
#[wasm_bindgen(js_name = redactTextJson)]
pub fn redact_text_json(text: &str) -> Result<String, JsValue> {
    Redactor::new().redact_text_json(text)
}

/// The engine version.
#[wasm_bindgen]
#[must_use]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
