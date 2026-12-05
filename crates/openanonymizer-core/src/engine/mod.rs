//! The redactor: analyse a text into non-overlapping matches, then replace them by typed placeholders or
//! surrogates.
use crate::detectors::{Match, Reason};
use crate::error::Error;
#[cfg(not(target_arch = "wasm32"))]
use crate::judge::ner::Settings as NerSettings;
#[cfg(not(target_arch = "wasm32"))]
use crate::judge::ner::{EntityKind, NamesModel, NerThresholds, Tagger};
use crate::judge::{Mode, Scorer};
use crate::rules;
use crate::surrogate::{Replace, SurrogateProfile};
use crate::Date;
use std::sync::Arc;

mod analyze;
mod builder;
mod keyed;
pub(crate) mod limits;
mod manifest;
mod mapping;
mod messages;
mod output;
mod replace;
mod resolve;
mod veto;

pub use builder::RedactorBuilder;
pub(crate) use keyed::PlaceholderKey;
pub use keyed::{DEFAULT_PLACEHOLDER_LENGTH, MIN_SURROGATE_KEY_BYTES, PLACEHOLDER_LENGTHS};
pub use manifest::Manifest;
use mapping::{apply, Naming, Surrogates};
pub use mapping::{Mapping, MappingEntry};
pub use messages::{ChatRedaction, Finding, Message};
use replace::Random;

/// The default of [`RedactorBuilder::max_input_bytes`]: 10 MiB.
pub const DEFAULT_MAX_INPUT_BYTES: usize = 10 << 20;

/// The entity type of the match that stands for text the engine could not finish scanning
/// ([`LimitPolicy::Mask`]); its reason is [`Reason::Limit`].
pub const UNSCANNED: &str = "UNSCANNED";

/// What a call does when its scan stops early: a rule on the backtracking engine reached its step limit, so the
/// text may hold personal data the call did not find. The engine never drops such a miss silently; this policy
/// decides how the caller learns of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LimitPolicy {
    /// Fail closed by masking (the default): the whole text becomes one [`UNSCANNED`] match, so a redaction
    /// replaces all of it with `<UNSCANNED_1>`, and the result is flagged incomplete. The whole text, not just
    /// the part around the stop, because a missed label or context word can decide a finding far from it.
    #[default]
    Mask,
    /// Fail closed by refusing: the call fails with [`Error::Incomplete`].
    Refuse,
    /// Fail open: the call returns what it found, flagged incomplete. Only for callers that check the flag
    /// ([`Analysis::complete`], [`Redaction::complete`], `"complete"` in the JSON) and act on it.
    Report,
}

impl LimitPolicy {
    /// The policy named `name`: `"mask"`, `"refuse"` or `"report"`, as the bindings and the CLI spell it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<LimitPolicy> {
        match name {
            "mask" => Some(LimitPolicy::Mask),
            "refuse" => Some(LimitPolicy::Refuse),
            "report" => Some(LimitPolicy::Report),
            _ => None,
        }
    }
}

/// The result of [`Redactor::analyze`]: the personal data found in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Analysis {
    /// The matches, sorted by start, non-overlapping; offsets are code points into the input text.
    pub matches: Vec<Match>,
    /// Whether the whole text was scanned. False when a rule stopped at its step limit; then `matches` follows the
    /// redactor's [`LimitPolicy`].
    pub complete: bool,
}

/// The result of a redaction: the redacted text and the matches it replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Redaction {
    /// The text with every match replaced by its placeholder or surrogate.
    pub text: String,
    /// The matches, sorted by start, non-overlapping; offsets are code points into the input text.
    pub matches: Vec<Match>,
    /// What replaced each match, in the order of `matches`: a placeholder, or a surrogate as written in the text.
    pub replacements: Vec<String>,
    /// Whether the whole text was scanned (see [`Analysis::complete`]).
    pub complete: bool,
}

static WARM_TEXTS: &[&str] = &[
    "Mi DNI es 12345678Z y mi IBAN ES91 2100 0418 4502 0005 1332, tarjeta 4111 1111 1111 1111.",
    "Steuer-ID: 12 345 678 901, BSN 123456782, PESEL 44051401359, NIR 1 84 12 76 451 089 46, mail a.b@example.com",
    "API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKL token ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "Паспорт серия МР № 602214, ЕГН 8206145235; ΑΦΜ 123456789; 身份证号 11010519491231002X; 电话 13800138000",
    "four one one one, one one one one, one one one one, one one one one; personnummer 811228-9874",
    "Env\u{ed}elo a Calle Mayor 12, 3\u{ba} B, 28013 Madrid; Adresse: Lindenweg 4, 10115 Berlin; 12 Oak Lane, Leeds LS6 2AB",
    "Visa ending in 4417, Karte **** **** **** 4417 exp 09/29, SSN ***-**-4417, my passport no. KR4417302",
    "Date of birth: 14.03.1982 (43 years old), born in Porto; last login from 81.2.69.160",
    "Ll\u{e1}mame al 612 345 678 o al +34 612 345 678; Tel. 030 24681357; call me on 020 7946 0958, mobile 07700 900123",
    "IMEI 864512037283917, MAC 00:1A:2B:3C:4D:5E, my location 40.4168, -3.7038; plate 1234 BCD, driving licence MORGA753116SM9IJ",
    "Find me at linkedin.com/in/jane-doe-123 or Instagram: @jane_doe99; Username: jdoe_77\n[10:42] Ana: see you\nBen wrote: ok",
    "CIF B12345678, VAT DE123456789, Company number 01234567, SIREN 732 829 320, KvK 69599084, REGON 123456785",
];

/// The redaction engine.
///
/// A `Redactor` is immutable after construction, `Send + Sync`, and cheap to clone and share: build one (with
/// [`Redactor::new`] or [`Redactor::builder`]) and use it from every thread.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools, reason = "independent on/off switches of the builder, not a state machine")]
pub struct Redactor {
    spoken: bool,
    addresses: bool,
    partials: bool,
    cross_message: bool,
    strict: bool,
    mode: Mode,
    /// The judge of Full mode (set by [`RedactorBuilder::try_build`] in that mode).
    judge: Option<Arc<dyn Scorer>>,
    /// The name tagger of Full mode: the judge model's, when it has one, or a tagger of the caller.
    /// The WebAssembly build has none.
    #[cfg(not(target_arch = "wasm32"))]
    tagger: Option<Arc<dyn Tagger>>,
    #[cfg(not(target_arch = "wasm32"))]
    names_model: NamesModel,
    /// The span thresholds of the name tagger set on the builder (None: the model's, else the engine's).
    #[cfg(not(target_arch = "wasm32"))]
    ner_thresholds: Option<NerThresholds>,
    today: Today,
    max_input_bytes: usize,
    on_limit: LimitPolicy,
    placeholder_key: Option<PlaceholderKey>,
    /// The length of the placeholder key in bytes.
    key_bytes: usize,
    /// The recipient and release the key is scoped to ([`RedactorBuilder::key_scope`]).
    key_scope: Option<(String, String)>,
    /// The key of that release, derived from the placeholder key by [`RedactorBuilder::try_build`].
    release_key: Option<PlaceholderKey>,
    placeholder_length: usize,
    replace: Replace,
    surrogate_profile: SurrogateProfile,
    random: Random,
    categories: crate::detectors::Categories,
}

/// Where a redactor reads "today" from, on every call.
#[derive(Clone, Copy, Debug)]
enum Today {
    /// The system clock (UTC).
    Clock,
    Fixed(Date),
    /// A function of the host, e.g. the JavaScript clock in WebAssembly.
    From(fn() -> Date),
}

impl Default for Redactor {
    fn default() -> Self {
        Redactor {
            spoken: true,
            addresses: true,
            partials: true,
            cross_message: true,
            strict: false,
            mode: Mode::Fast,
            judge: None,
            #[cfg(not(target_arch = "wasm32"))]
            tagger: None,
            #[cfg(not(target_arch = "wasm32"))]
            names_model: NamesModel::Auto,
            #[cfg(not(target_arch = "wasm32"))]
            ner_thresholds: None,
            today: Today::Clock,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            on_limit: LimitPolicy::Mask,
            placeholder_key: None,
            key_bytes: 0,
            key_scope: None,
            release_key: None,
            placeholder_length: DEFAULT_PLACEHOLDER_LENGTH,
            replace: Replace::Placeholder,
            surrogate_profile: SurrogateProfile::Invalid,
            random: Random::System,
            categories: crate::detectors::Categories::default(),
        }
    }
}

impl Redactor {
    /// A redactor with the default options (spoken values and cross-message values on, strict off, the system
    /// clock for "today").
    #[must_use]
    pub fn new() -> Redactor {
        Redactor::default()
    }

    /// A builder for non-default options.
    pub fn builder() -> RedactorBuilder {
        RedactorBuilder::new(Redactor::default())
    }

    /// A builder that starts from this redactor's options; its judge, if any, is shared, not loaded again.
    pub fn to_builder(&self) -> RedactorBuilder {
        RedactorBuilder::new(self.clone())
    }

    /// Whether spoken (spelt-out) values are detected.
    #[must_use]
    pub fn spoken(&self) -> bool {
        self.spoken
    }

    /// Whether postal addresses are detected.
    #[must_use]
    pub fn addresses(&self) -> bool {
        self.addresses
    }

    /// Whether partly disclosed values are detected.
    #[must_use]
    pub fn partials(&self) -> bool {
        self.partials
    }

    /// Whether [`Redactor::redact_messages`] looks for values split across two user messages.
    #[must_use]
    pub fn cross_message(&self) -> bool {
        self.cross_message
    }

    /// Whether the strict rule switches are on ([`RedactorBuilder::strict`]; not Full mode, which leaves them
    /// off).
    #[must_use]
    pub fn strict(&self) -> bool {
        self.strict
    }

    /// The mode.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The judge and its threshold, in Full mode.
    fn active_judge(&self) -> Option<(&dyn Scorer, f64)> {
        Some((self.judge.as_deref()?, self.mode.threshold()?))
    }

    /// Whether people's names are detected.
    #[must_use]
    pub fn names(&self) -> bool {
        self.categories.names
    }

    /// Whether Full mode runs the name tagger of the judge model (not in the WebAssembly build).
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn names_model(&self) -> NamesModel {
        self.names_model
    }

    /// The name tagger and what it reports, when the mode runs it: Full mode, a tagger, and
    /// [`NamesModel`] not `Off`. It always reports organisations, and people when names are on.
    ///
    /// # Errors
    /// [`Error::Judge`] with [`NamesModel::Always`] when the judge model has no tagger, and when the builder's
    /// [`NerThresholds`] are not probabilities (NaN or outside [0, 1]).
    #[cfg(not(target_arch = "wasm32"))]
    fn active_tagger(&self) -> Result<Option<(&dyn Tagger, NerSettings)>, Error> {
        let persons = self.categories.names;
        if self.names_model == NamesModel::Off || !self.mode.judges() {
            return Ok(None);
        }
        let Some(tagger) = self.tagger.as_deref() else {
            return match self.names_model {
                NamesModel::Always => Err(Error::Judge {
                    message: "the judge model has no tagger, and the names model is \"always\"".to_owned(),
                }),
                _ => Ok(None),
            };
        };
        if let Some(t) = self.ner_thresholds.filter(|t| !t.is_valid()) {
            return Err(Error::Judge {
                message: format!(
                    "the name tagger's thresholds must be probabilities in [0, 1], got person {} and organisation {}",
                    t.person, t.org
                ),
            });
        }
        let thresholds = self.ner_thresholds.unwrap_or_else(|| {
            let base = NerThresholds::fallback(self.mode).unwrap_or(NerThresholds { person: 1.0, org: 1.0 });
            let of = |kind, own: f64| tagger.threshold(self.mode, kind).unwrap_or(own);
            NerThresholds { person: of(EntityKind::Person, base.person), org: of(EntityKind::Organization, base.org) }
        });
        Ok(Some((tagger, NerSettings { thresholds, persons })))
    }

    /// The span thresholds the name tagger runs with, when this redactor runs it (for the golden check of the judge
    /// modes).
    #[cfg(not(target_arch = "wasm32"))]
    #[doc(hidden)]
    #[must_use]
    pub fn ner_thresholds_in_use(&self) -> Option<NerThresholds> {
        self.active_tagger().ok().flatten().map(|(_, settings)| settings.thresholds)
    }

    /// Whether quasi-identifiers are detected.
    #[must_use]
    pub fn quasi(&self) -> bool {
        self.categories.quasi
    }

    /// Whether special categories of personal data are detected.
    #[must_use]
    pub fn special(&self) -> bool {
        self.categories.special
    }

    /// The fixed "today", or None when it is read on every call (from the system clock or a source).
    #[must_use]
    pub fn today(&self) -> Option<Date> {
        match self.today {
            Today::Fixed(d) => Some(d),
            Today::Clock | Today::From(_) => None,
        }
    }

    /// The largest input a call accepts, in UTF-8 bytes.
    #[must_use]
    pub fn max_input_bytes(&self) -> usize {
        self.max_input_bytes
    }

    /// What a call does when its scan stops early.
    #[must_use]
    pub fn on_limit(&self) -> LimitPolicy {
        self.on_limit
    }

    /// The key of keyed placeholders and surrogates: the placeholder key, or the key of its release when it is
    /// [scoped](RedactorBuilder::key_scope).
    pub(super) fn key(&self) -> Option<&PlaceholderKey> {
        self.release_key.as_ref().or(self.placeholder_key.as_ref())
    }

    /// Whether the placeholder key is scoped to one release and recipient ([`RedactorBuilder::key_scope`]).
    #[must_use]
    pub fn key_scoped(&self) -> bool {
        self.key_scope.is_some()
    }

    /// Whether the mode is keyed placeholders (`<TYPE_hex>`). It names the mode: in surrogate mode with a key, the
    /// types without a surrogate rule get keyed placeholders too, and this is false.
    #[must_use]
    pub fn keyed_placeholders(&self) -> bool {
        self.replace == Replace::Keyed
    }

    /// What a match is replaced by.
    #[must_use]
    pub fn replace(&self) -> Replace {
        self.replace
    }

    /// The surrogate profile (used in [`Replace::Surrogate`] mode).
    #[must_use]
    pub fn surrogate_profile(&self) -> SurrogateProfile {
        self.surrogate_profile
    }

    /// The number of hex digits of a keyed placeholder.
    #[must_use]
    pub fn placeholder_length(&self) -> usize {
        self.placeholder_length
    }

    /// The result of a scan of `text` under the redactor's [`LimitPolicy`].
    fn settle(&self, text: &str, matches: Vec<Match>, complete: bool) -> Result<Analysis, Error> {
        if complete {
            return Ok(Analysis { matches, complete });
        }
        match self.on_limit {
            LimitPolicy::Mask => Ok(Analysis { matches: vec![unscanned(text)], complete }),
            LimitPolicy::Refuse => Err(Error::Incomplete),
            LimitPolicy::Report => Ok(Analysis { matches, complete }),
        }
    }

    /// [`Error::InputTooLarge`] when an input of `len` bytes exceeds the limit.
    fn check_size(&self, len: usize) -> Result<(), Error> {
        if len > self.max_input_bytes {
            return Err(Error::InputTooLarge { len, limit: self.max_input_bytes });
        }
        Ok(())
    }

    /// Compile the cue tables and the patterns of the main paths now instead of lazily on first use, so the first
    /// requests are not slow (a few seconds natively). The compiled patterns live in process-global caches shared
    /// by every `Redactor`. Safe to call more than once and from any thread.
    ///
    /// # Panics
    /// If a pattern of the tables fails to compile; [`Redactor::try_warm_up`] reports that as an error instead.
    pub fn warm_up(&self) {
        crate::cues::warm_up();
        // the per-language patterns of `local_type` stay lazy: few of them are ever used
        // the date only decides results, which are dropped: any date compiles the same patterns
        let warm = |t: &str| {
            let _ = self.find(t, openanonymizer_stdnum::FALLBACK_TODAY);
        };
        // on all cores, each text compiling the patterns it reaches; the helper threads keep no search state
        #[cfg(feature = "parallel")]
        {
            use rayon::prelude::*;
            WARM_TEXTS.par_iter().for_each(|t| crate::matching::transient(|| warm(t)));
        }
        #[cfg(not(feature = "parallel"))]
        for t in WARM_TEXTS {
            warm(t);
        }
    }

    /// Check that every pattern of the tables compiles, then [`warm_up`](Redactor::warm_up), then in Full
    /// mode load the judge model and its name tagger: a fail-fast start-up check for services and bindings.
    /// It costs about twice `warm_up` (each pattern is also compiled once on its own), plus the model load.
    ///
    /// # Errors
    /// The first pattern that fails to compile; [`Error::Judge`] when the judge model cannot be loaded, or has no
    /// tagger while the [names model](RedactorBuilder::names_model) is [`NamesModel::Always`].
    pub fn try_warm_up(&self) -> Result<(), Error> {
        if let Some(e) = rules::check_patterns().into_iter().next() {
            return Err(e);
        }
        self.warm_up();
        if let Some((scorer, _)) = self.active_judge() {
            scorer.warm_up()?;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((tagger, _)) = self.active_tagger()? {
            tagger.warm_up()?;
        }
        Ok(())
    }

    /// The "today" of this call.
    #[allow(clippy::unnecessary_wraps, reason = "on wasm32 there is no clock: a redactor without a date fails there")]
    fn today_now(&self) -> Result<Date, Error> {
        match self.today {
            Today::Fixed(d) => Ok(d),
            Today::From(source) => Ok(source()),
            #[cfg(not(target_arch = "wasm32"))]
            Today::Clock => Ok(Date::today_utc()),
            #[cfg(target_arch = "wasm32")]
            Today::Clock => Err(Error::NoClock),
        }
    }

    /// Redact `text` with a fresh [`Mapping`]: placeholders numbered from 1, or keyed
    /// ([`placeholder_key`](RedactorBuilder::placeholder_key)).
    ///
    /// ```
    /// use openanonymizer_core::Redactor;
    ///
    /// let out = Redactor::new().redact("Write to ana.example@example.org")?;
    /// assert_eq!(out.text, "Write to <EMAIL_1>");
    /// assert_eq!(out.matches[0].kind, "EMAIL");
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InputTooLarge`] when `text` is longer than [`max_input_bytes`](RedactorBuilder::max_input_bytes).
    pub fn redact(&self, text: &str) -> Result<Redaction, Error> {
        self.redact_with(text, &mut Mapping::new())
    }

    /// Redact `text`, taking placeholders or surrogates from (and adding new ones to) `mapping`. On an error
    /// `mapping` is unchanged.
    ///
    /// # Errors
    /// As [`Redactor::redact`]; in surrogate mode without a key, [`Error::NoRandom`] when the mapping has no key yet
    /// and no random source is available.
    pub fn redact_with(&self, text: &str, mapping: &mut Mapping) -> Result<Redaction, Error> {
        let Analysis { matches, complete } = self.analyze(text)?;
        let (text, replacements) = self.replace_matches(text, &matches, mapping)?;
        Ok(Redaction { text, matches, replacements, complete })
    }

    /// Analyse many texts, one result per text (an error fails only its own text). With the `parallel` feature
    /// (default; not in WASM) they run on the global rayon pool; call it inside `pool.install(..)` to use a pool
    /// of your own.
    #[must_use]
    pub fn analyze_batch<S: AsRef<str> + Sync>(&self, texts: &[S]) -> Vec<Result<Analysis, Error>> {
        map_texts(texts, |t| self.analyze(t))
    }

    /// [`Redactor::redact_text_json`] for many texts, as [`Redactor::analyze_batch`].
    #[must_use]
    pub fn redact_batch_json<S: AsRef<str> + Sync>(&self, texts: &[S]) -> Vec<Result<String, Error>> {
        map_texts(texts, |t| self.redact_text_json(t))
    }
}

/// The match that masks all of `text` when its scan stopped early.
fn unscanned(text: &str) -> Match {
    Match::new(0, text.chars().count(), UNSCANNED, text, Reason::Limit)
}

/// `texts.map(f)`, on all cores with the `parallel` feature.
fn map_texts<S: AsRef<str> + Sync, T: Send>(texts: &[S], f: impl Fn(&str) -> T + Sync + Send) -> Vec<T> {
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        texts.par_iter().map(|t| f(t.as_ref())).collect()
    }
    #[cfg(not(feature = "parallel"))]
    {
        texts.iter().map(|t| f(t.as_ref())).collect()
    }
}

#[cfg(test)]
mod tests;
