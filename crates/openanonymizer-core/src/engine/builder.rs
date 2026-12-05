//! [`RedactorBuilder`]: the options of a [`Redactor`].
use super::keyed::{PlaceholderKey, MIN_SURROGATE_KEY_BYTES, PLACEHOLDER_LENGTHS};
use super::replace::Random;
use super::{LimitPolicy, Redactor, Today};
use crate::error::Error;
use crate::judge::ner::Tagger;
#[cfg(not(target_arch = "wasm32"))]
use crate::judge::ner::{NamesModel, NerThresholds};
use crate::judge::published::{model_dir, published_model};
use crate::judge::{Mode, Scorer, JUDGE_DIR_ENV};
use crate::surrogate::{Replace, SurrogateProfile};
use crate::Date;
use std::path::PathBuf;
use std::sync::Arc;

/// Builds a [`Redactor`] with non-default options.
///
/// ```
/// use openanonymizer_core::{Date, Redactor};
///
/// let r = Redactor::builder().spoken(false).today(Date::new(2026, 1, 15)?).build();
/// assert!(!r.spoken());
/// # Ok::<(), openanonymizer_core::Error>(())
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct RedactorBuilder {
    inner: Redactor,
    /// The model directory of the judge, when it is to be loaded from one.
    judge_model: Option<PathBuf>,
    /// Intra-op threads of a judge model loaded from a directory (None: the model crate's default).
    judge_threads: Option<usize>,
    /// The ONNX Runtime library of a judge model loaded from a directory (None: the model crate's search).
    onnxruntime: Option<PathBuf>,
}

impl RedactorBuilder {
    /// A builder that starts from `inner`.
    pub(super) fn new(inner: Redactor) -> RedactorBuilder {
        RedactorBuilder { inner, judge_model: None, judge_threads: None, onnxruntime: None }
    }

    /// Also detect identifiers spelt out in words ("four one one one ..."). Default: true.
    pub fn spoken(mut self, on: bool) -> Self {
        self.inner.spoken = on;
        self
    }

    /// Also detect postal addresses (street lines, postcodes with their city, labelled address fields and address
    /// records in JSON or tables). Default: true.
    pub fn addresses(mut self, on: bool) -> Self {
        self.inner.addresses = on;
        self
    }

    /// Also detect partly disclosed values: masked runs ("**** **** **** 4417", "***-**-4417"), last-N phrases
    /// ("Visa ending in 4417") and partial-value fields ("`card_last4`: 4417"). Default: true.
    pub fn partials(mut self, on: bool) -> Self {
        self.inner.partials = on;
        self
    }

    /// In [`Redactor::redact_messages`], also look for a value split across two consecutive user messages.
    /// Default: true.
    pub fn cross_message(mut self, on: bool) -> Self {
        self.inner.cross_message = on;
        self
    }

    /// Detect people's names (`PERSON`) from rules: labelled name and role fields, letter greetings, closings and
    /// signatures, chat speakers, e-mail display names, given names of the built-in list before a surname, after a
    /// title or in a person context, and every other occurrence of a name found (in the text, and in every message
    /// of a chat request). Default: true.
    pub fn names(mut self, on: bool) -> Self {
        self.inner.categories.names = on;
        self
    }

    /// Whether Full mode runs the name tagger of the judge model, which finds people's names in
    /// running text, and organisations, that no rule or judge match covers.
    /// [`NamesModel::Auto`] (the default) runs it when the model has one, [`NamesModel::Always`] fails without
    /// it, [`NamesModel::Off`] leaves names and organisations to the rules. Fast mode never runs it. Not in the WebAssembly build, which has no name tagger.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn names_model(mut self, setting: NamesModel) -> Self {
        self.inner.names_model = setting;
        self
    }

    /// A name tagger of your own for Full mode, in place of the judge model's; it runs with
    /// [`names_model`](Self::names_model) `Auto` or `Always`. A later [`judge_model`](Self::judge_model) replaces
    /// it with that model's. Not in the WebAssembly build.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn tagger(mut self, tagger: Arc<dyn Tagger>) -> Self {
        self.inner.tagger = Some(tagger);
        self
    }

    /// The span thresholds of the name tagger, for the redactor's mode. Default: the values the model's
    /// `config.json` was calibrated for, else [`NerThresholds::fallback`]. Each must be a probability: with NaN or
    /// a value outside [0, 1], every call that runs the tagger fails with [`Error::Judge`]. Not in the WebAssembly
    /// build.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ner_thresholds(mut self, thresholds: NerThresholds) -> Self {
        self.inner.ner_thresholds = Some(thresholds);
        self
    }

    /// Detect quasi-identifiers (`QUASI_AGE`, `QUASI_GENDER`, `QUASI_NATIONALITY`, `QUASI_OCCUPATION`,
    /// `QUASI_PLACE`): values of labelled fields, in a text that names a person. Default: false.
    pub fn quasi(mut self, on: bool) -> Self {
        self.inner.categories.quasi = on;
        self
    }

    /// Detect special categories of personal data (`SPECIAL_HEALTH`, `SPECIAL_RELIGION`, `SPECIAL_ETHNICITY`,
    /// `SPECIAL_CRIMINAL`, `SPECIAL_POLITICS`, `SPECIAL_BIOMETRIC`): values of labelled fields, in a text that names
    /// a person. Default: false.
    pub fn special(mut self, on: bool) -> Self {
        self.inner.categories.special = on;
        self
    }

    /// The strict rule switches, in any mode (Full mode leaves them off): a value that passes its validator needs
    /// no label (the national-ID registry), and an unlabelled credential is taken on its entropy (secrets). The
    /// switches apply on the text and on its spoken and noise views; the noise view still asks for a label next to
    /// digits it only regrouped. Every detector reads the switch from [`Cues::strict`](crate::cues::Cues::strict).
    /// Default: false.
    pub fn strict(mut self, on: bool) -> Self {
        self.inner.strict = on;
        self
    }

    /// The mode: [`Mode::Fast`] (the default) runs the rules alone; [`Mode::Full`] also runs the judge on the
    /// shapes the rules left uncovered, and the judge model's name tagger ([`names_model`](Self::names_model)). The
    /// judge comes from [`judge`](Self::judge), else from the model directory of
    /// [`judge_model`](Self::judge_model), else from the directory in the environment variable
    /// [`JUDGE_DIR_ENV`] (`OPENANONYMIZER_JUDGE_DIR`), else from the published model in the local cache, which
    /// [`try_build`](Self::try_build) downloads first when it is not there ([`download_model`](crate::download_model)).
    pub fn mode(mut self, mode: Mode) -> Self {
        self.inner.mode = mode;
        self
    }

    /// The judge model directory of Full mode: it holds `tokenizer.json` and `model_int8.onnx`, and
    /// optionally `config.json`, which says whether the network also has a name tagger. Its files are checked when
    /// the redactor is built and loaded on the first text that needs the model. Needs the `model` feature; Fast
    /// mode ignores it. Replaces a [`judge`](Self::judge) and a name tagger set before.
    pub fn judge_model(mut self, dir: impl Into<PathBuf>) -> Self {
        self.judge_model = Some(dir.into());
        self.inner.judge = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.inner.tagger = None;
        }
        self
    }

    /// The number of threads the judge model runs each batch on (at least 1). Default: the available cores, at
    /// most 8. Applies to a model loaded from a directory, not to a [`judge`](Self::judge).
    pub fn judge_threads(mut self, threads: usize) -> Self {
        self.judge_threads = Some(threads.max(1));
        self
    }

    /// The ONNX Runtime library the judge model runs on: a path to Microsoft's official `libonnxruntime.so`,
    /// `libonnxruntime.dylib` or `onnxruntime.dll` (1.17 or newer). Default: the path in the environment variable
    /// `ORT_DYLIB_PATH`, else the library in the model directory, else the system's library search path. This
    /// option comes first. The library loads with the model, once per process: the first judge model to load picks
    /// it for every redactor of the process. Applies to a model loaded from a directory, not to a
    /// [`judge`](Self::judge); needs the `model` feature.
    pub fn onnxruntime(mut self, library: impl Into<PathBuf>) -> Self {
        self.onnxruntime = Some(library.into());
        self
    }

    /// A judge of your own for Full mode, in place of a model directory: one probability per judge
    /// input ([`judge_input`](crate::judge::judge_input)). Replaces a [`judge_model`](Self::judge_model) set
    /// before.
    pub fn judge(mut self, scorer: Arc<dyn Scorer>) -> Self {
        self.inner.judge = Some(scorer);
        self.judge_model = None;
        self
    }

    /// A fixed "today" for the date-dependent checks (recent birth dates, date stamps, the birth date inside some
    /// national IDs). Default: the system clock (UTC), read on every call.
    pub fn today(mut self, date: Date) -> Self {
        self.inner.today = Today::Fixed(date);
        self
    }

    /// Read "today" from `source` on every call: for a host whose clock the engine cannot read itself, such as
    /// the JavaScript clock of a WebAssembly build.
    pub fn today_from(mut self, source: fn() -> Date) -> Self {
        self.inner.today = Today::From(source);
        self
    }

    /// Read "today" from the system clock (UTC) on every call (the default). On `wasm32-unknown-unknown`, which has
    /// no clock, every call then fails with [`Error::NoClock`]: use [`today`](Self::today) or
    /// [`today_from`](Self::today_from) there.
    pub fn clock(mut self) -> Self {
        self.inner.today = Today::Clock;
        self
    }

    /// The largest input a call accepts, in UTF-8 bytes; a larger one fails with [`Error::InputTooLarge`] before
    /// any work is done. For a chat request the limit applies to the request as a whole: the JSON text for
    /// [`Redactor::redact_messages_json`], the sum of the texts for [`Redactor::redact_messages`]. Default:
    /// [`DEFAULT_MAX_INPUT_BYTES`](super::DEFAULT_MAX_INPUT_BYTES) (10 MiB). Time and memory grow with the input (a call keeps several
    /// code-point copies of it, 4 to 28 bytes per character each); `usize::MAX` turns the check off.
    pub fn max_input_bytes(mut self, limit: usize) -> Self {
        self.inner.max_input_bytes = limit;
        self
    }

    /// What a call does when its scan stops early (a rule on the backtracking engine reached its step limit).
    /// Default: [`LimitPolicy::Mask`], which fails closed.
    pub fn on_limit(mut self, policy: LimitPolicy) -> Self {
        self.inner.on_limit = policy;
        self
    }

    /// Name placeholders by `key` instead of numbering them: each becomes `<TYPE_hex>`, where `hex` is the
    /// lowercase hex of HMAC-SHA256(`key`, type + `"\x1f"` + value), cut to
    /// [`placeholder_length`](Self::placeholder_length) digits. The same type, value and key give the same
    /// placeholder in every call, file and process. The [`Mapping`](super::Mapping) is still built, so the caller can map
    /// placeholders back to values; when two values of a type would share a tag there, the later one gets the next
    /// longer one. Anyone holding the key can test a guessed value against a placeholder (docs/security.md).
    ///
    /// ```
    /// use openanonymizer_core::Redactor;
    ///
    /// let r = Redactor::builder().placeholder_key(b"a synthetic key").build();
    /// let a = r.redact("Write to ana.example@example.org")?.text;
    /// let b = r.redact("Copy ana.example@example.org")?.text;
    /// assert_eq!(a, "Write to <EMAIL_40c178ec7a9f>");
    /// assert_eq!(b, "Copy <EMAIL_40c178ec7a9f>");
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// The key is also the key of [surrogates](Replace::Surrogate): this switches numbered placeholders to keyed
    /// ones, and leaves surrogate mode as it is.
    ///
    /// # Panics
    /// When `key` is empty.
    pub fn placeholder_key(mut self, key: impl AsRef<[u8]>) -> Self {
        let key = key.as_ref();
        assert!(!key.is_empty(), "a placeholder key must not be empty");
        self.inner.placeholder_key = Some(PlaceholderKey::new(key));
        self.inner.key_bytes = key.len();
        if self.inner.replace == Replace::Placeholder {
            self.inner.replace = Replace::Keyed;
        }
        self
    }

    /// Drop any placeholder key: keyed placeholders become numbered ones (`<TYPE_n>`, the default), and surrogates
    /// get a random key per mapping.
    pub fn numbered_placeholders(mut self) -> Self {
        self.inner.placeholder_key = None;
        self.inner.key_bytes = 0;
        if self.inner.replace == Replace::Keyed {
            self.inner.replace = Replace::Placeholder;
        }
        self
    }

    /// What a match is replaced by: a numbered placeholder ([`Replace::Placeholder`], the default), a keyed one
    /// ([`Replace::Keyed`], which needs a [`placeholder_key`](Self::placeholder_key)), or a surrogate
    /// ([`Replace::Surrogate`]): a fake value of the same type, country and layout, for the types with a surrogate
    /// rule, and a placeholder (keyed when there is a key) for the others.
    ///
    /// Surrogates come from HMAC-SHA256 under the placeholder key, so the same value gets the same surrogate in
    /// every call with that key; without a key, from a random key drawn once per [`Mapping`](super::Mapping). A
    /// surrogate never equals its original, another surrogate or any original its mapping holds when it is drawn.
    /// The output is still pseudonymised data while the key or the mapping exists (docs/security.md).
    ///
    /// ```
    /// use openanonymizer_core::{Redactor, Replace};
    ///
    /// let r = Redactor::builder().replace(Replace::Surrogate).placeholder_key(b"a synthetic surrogate key").build();
    /// let out = r.redact("Llámame al +34 612 345 678")?;
    /// assert!(out.text.starts_with("Llámame al +34 "));
    /// assert!(!out.text.contains("612 345 678"));
    /// assert_eq!(out.text, r.redact("Llámame al +34 612 345 678")?.text, "the same under the same key");
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    pub fn replace(mut self, replace: Replace) -> Self {
        self.inner.replace = replace;
        self
    }

    /// Scope the placeholder key to one release for one recipient: keyed placeholders and surrogates then come
    /// from HMAC-SHA256(key, "oa-release/v1" ‖ U+001F ‖ `recipient` ‖ U+001F ‖ `release`) instead of the key
    /// itself, so two releases made from one key cannot be joined by their replacements. Without a scope the same
    /// value gets the same replacement in every release made with the key, which the run manifest records as
    /// `"scope": "cross-release"`.
    ///
    /// ```
    /// use openanonymizer_core::{Redactor, Replace};
    ///
    /// let key = b"a synthetic key, 32 bytes long..";
    /// let r = |release: &str| {
    ///     Redactor::builder().replace(Replace::Surrogate).placeholder_key(key).key_scope("clinic", release).build()
    /// };
    /// let text = "Llámame al +34 612 345 678";
    /// assert_ne!(r("2026-q4").redact(text)?.text, r("2027-q1").redact(text)?.text);
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    pub fn key_scope(mut self, recipient: &str, release: &str) -> Self {
        self.inner.key_scope = Some((recipient.to_owned(), release.to_owned()));
        self
    }

    /// How much of the original a surrogate keeps: [`SurrogateProfile::Invalid`] (the default: deliberately invalid
    /// values) or [`SurrogateProfile::Valid`] (valid values, which may be a real person's). Placeholder modes
    /// ignore it.
    pub fn surrogate_profile(mut self, profile: SurrogateProfile) -> Self {
        self.inner.surrogate_profile = profile;
        self
    }

    /// Draw random bytes from `source` instead of the operating system: for a host the engine cannot read one from
    /// itself, such as `crypto.getRandomValues` in WebAssembly. `source` fills the buffer and returns whether it
    /// could; when it cannot, a call that needs a random key fails with [`Error::NoRandom`].
    pub fn random_from(mut self, source: fn(&mut [u8]) -> bool) -> Self {
        self.inner.random = Random::From(source);
        self
    }

    /// The number of hex digits of a keyed placeholder, from 8 to 16 ([`PLACEHOLDER_LENGTHS`]). Default:
    /// [`DEFAULT_PLACEHOLDER_LENGTH`](super::DEFAULT_PLACEHOLDER_LENGTH) (12). Numbered placeholders ignore it.
    ///
    /// # Panics
    /// When `digits` is outside [`PLACEHOLDER_LENGTHS`].
    pub fn placeholder_length(mut self, digits: usize) -> Self {
        assert!(
            PLACEHOLDER_LENGTHS.contains(&digits),
            "a placeholder length must be from {} to {} hex digits, got {digits}",
            PLACEHOLDER_LENGTHS.start(),
            PLACEHOLDER_LENGTHS.end()
        );
        self.inner.placeholder_length = digits;
        self
    }

    /// The configured redactor.
    ///
    /// # Panics
    /// In Full mode, when the redactor has no judge, and for keyed placeholders without a key (see
    /// [`try_build`](Self::try_build), which returns those as errors instead).
    #[must_use]
    pub fn build(self) -> Redactor {
        self.try_build().unwrap_or_else(|e| panic!("{e}"))
    }

    /// The configured redactor. In Full mode the judge is set up here: a [`judge`](Self::judge)
    /// as given, or a model directory whose files exist: [`judge_model`](Self::judge_model), else
    /// `OPENANONYMIZER_JUDGE_DIR`, else the published model in the cache, downloaded into it (about 350 MB, once)
    /// when it is not there yet and `OPENANONYMIZER_OFFLINE` is not set. The model itself loads on first use.
    ///
    /// ```
    /// use openanonymizer_core::{Error, Mode, Redactor};
    ///
    /// let missing = Redactor::builder().mode(Mode::Full).judge_model("/no/such/model").try_build();
    /// assert!(matches!(missing, Err(Error::JudgeModel { .. })));
    /// assert!(Redactor::builder().mode(Mode::Fast).try_build().is_ok());
    /// ```
    ///
    /// # Errors
    /// [`Error::JudgeModel`] in Full mode without a judge: a directory or file that does not exist,
    /// no model in the cache while downloading is off, or a build without the `model` feature;
    /// [`Error::ModelDownload`] when the published model cannot be downloaded or fails its check;
    /// [`Error::InvalidOption`] for [`Replace::Keyed`] without a placeholder key, for surrogates with a key of
    /// fewer than [`MIN_SURROGATE_KEY_BYTES`] bytes, and for a key scope that contains U+001F.
    pub fn try_build(self) -> Result<Redactor, Error> {
        let mut r = self.inner;
        let invalid = |message: String| Err(Error::InvalidOption { message });
        if r.replace == Replace::Keyed && r.placeholder_key.is_none() {
            return invalid("keyed placeholders need a placeholder key".into());
        }
        if r.replace == Replace::Surrogate && r.placeholder_key.is_some() && r.key_bytes < MIN_SURROGATE_KEY_BYTES {
            return invalid(format!(
                "a surrogate key needs at least {MIN_SURROGATE_KEY_BYTES} bytes (32 random bytes are recommended), \
                 got {}",
                r.key_bytes
            ));
        }
        r.release_key = match (&r.placeholder_key, &r.key_scope) {
            (_, Some((recipient, release))) if format!("{recipient}{release}").contains('\x1f') => {
                return invalid("a key scope must not contain U+001F".into());
            }
            (Some(key), Some((recipient, release))) => Some(key.scoped(recipient, release)),
            _ => None,
        };
        if !r.mode.judges() || (r.judge.is_some() && self.judge_model.is_none()) {
            return Ok(r);
        }
        let dir = model_dir(self.judge_model, std::env::var_os(JUDGE_DIR_ENV), published_model)?;
        let (scorer, tagger) = model_scorer(&dir, self.judge_threads, self.onnxruntime)?;
        r.judge = Some(scorer);
        #[cfg(not(target_arch = "wasm32"))]
        if r.tagger.is_none() {
            r.tagger = tagger;
        }
        #[cfg(target_arch = "wasm32")]
        drop(tagger);
        Ok(r)
    }
}

/// A judge model and, when its network has one, its name tagger.
type ModelParts = (Arc<dyn Scorer>, Option<Arc<dyn Tagger>>);

/// The judge model of the directory `dir`, checked but not loaded, and the same model as a name tagger when its
/// configuration has one.
#[cfg(feature = "model")]
fn model_scorer(dir: &std::path::Path, threads: Option<usize>, runtime: Option<PathBuf>) -> Result<ModelParts, Error> {
    let defaults = openanonymizer_model::Options::default();
    let options = openanonymizer_model::Options { threads: threads.unwrap_or(defaults.threads), runtime };
    match openanonymizer_model::Classifier::with_options(dir, options) {
        Ok(c) => {
            let c = Arc::new(c);
            let tagger = c.has_tagger().then(|| Arc::clone(&c) as Arc<dyn Tagger>);
            Ok((c, tagger))
        }
        Err(e) => Err(Error::JudgeModel { message: e.to_string() }),
    }
}

/// Without the `model` feature there is no model to load.
#[cfg(not(feature = "model"))]
fn model_scorer(
    dir: &std::path::Path,
    _threads: Option<usize>,
    _runtime: Option<PathBuf>,
) -> Result<ModelParts, Error> {
    Err(Error::JudgeModel {
        message: format!(
            "this build has no model support (the `model` feature), so the model in {} cannot be used",
            dir.display()
        ),
    })
}
