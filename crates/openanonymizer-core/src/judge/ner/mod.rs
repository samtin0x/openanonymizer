//! The name tagger of Full mode: people's names and organisations from the token heads of the
//! judge's network.
//!
//! A [`Tagger`] reads a text and returns, per token, the probabilities of `O`, `B` and `I` on each of its heads
//! (`GIVEN`, `FAMILY`, `ORG`, `LOC`): [`Tagged`]. [`decode`] turns them into entities as the model contract
//! and its reference decoder (which `ner-parity` compares with) do:
//!
//! 1. **Tags:** per head, the most probable of `O`, `B`, `I` (the first on a tie).
//! 2. **Given against family:** a token tagged on both name heads keeps the head with the higher score
//!    `s = 1 - P(O)` and becomes `O` on the other; on a tie it keeps `GIVEN`.
//! 3. **BIO repair:** an `I` after an `O` of its head (or first) becomes `B`.
//! 4. **Entities:** a `B` and the `I`s after it; the span runs from the first token's start to the last token's
//!    end, the score is the mean `s` of its tokens.
//! 5. **Word snap** ([`snap`]): a span outside the scripts written without spaces grows to whole words, then
//!    loses leading apostrophes and hyphens, a possessive `'s`, trailing punctuation and white space. Entities of
//!    one head that now overlap merge (their score is the token-weighted mean).
//! 6. **Persons:** given and family names next to each other join one `PERSON` (gap: spaces or tabs, one hyphen,
//!    a particle between spaces, or `", "` from a family to a given name); its score is the best part's.
//! 7. **Organisations:** each `ORG` entity. 8. **Places:** each `LOC` entity, reported in the scored output only.
//! 9. **Thresholds:** a person or organisation is kept when its score reaches the mode's threshold
//!    ([`NerThresholds`]); organisations only when they are asked for.
//! 10. **Overlaps:** a person or organisation stays only when it beats every overlapping entity of the other type:
//!     the longer wins, then the higher score, then the organisation.
//!
//! The engine then filters the kept entities against the rules (the `filters` module): the rules win, and the model
//! only adds. The WebAssembly build (`wasm32`), which runs Fast mode only, leaves the decoder, that step and their
//! word lists out, so the tagger never runs there and adds nothing to its size.
use crate::error::Error;
use crate::judge::Mode;
use std::fmt;

#[cfg(not(target_arch = "wasm32"))]
mod decode;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod filters;

#[cfg(not(target_arch = "wasm32"))]
pub use decode::{decode, is_letter, is_unspaced, is_word_char, snap, Decoded, UNSPACED};

/// The entity type of an organisation's name, which the name tagger reports when organisations are asked for.
pub const ORGANIZATION: &str = "ORGANIZATION";

/// The probability, per token, of each tag of each head: what a [`Tagger`] returns for a text.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Tagged {
    /// The heads, in the order of each token's [`Token::probs`] (`GIVEN`, `FAMILY`, `ORG`, `LOC`; others are
    /// ignored).
    pub heads: Vec<String>,
    /// The heads whose entities may be reported (`GIVEN`, `FAMILY`, `ORG`).
    pub emit: Vec<String>,
    /// The tokens to decode, in text order: no special tokens, none with empty offsets.
    pub tokens: Vec<Token>,
    /// The windows the network ran on (for the statistics).
    pub windows: usize,
    /// False when only the start of the text was tagged (it needed more windows than the tagger runs). The engine
    /// leaves the rest to the rules and the judge; the analysis stays complete.
    pub complete: bool,
}

impl Tagged {
    /// The tagged tokens of a text, with the four heads of schema 2 and the default emitted heads.
    #[must_use]
    pub fn new(tokens: Vec<Token>) -> Tagged {
        let names = |v: &[&str]| v.iter().map(|&h| h.to_owned()).collect();
        Tagged {
            heads: names(&HEADS),
            emit: names(&HEADS[..3]),
            windows: usize::from(!tokens.is_empty()),
            tokens,
            complete: true,
        }
    }
}

/// The heads of schema 2, in order.
pub const HEADS: [&str; 4] = ["GIVEN", "FAMILY", "ORG", "LOC"];

/// One token of a [`Tagged`] text.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Token {
    /// The token id (for the parity checks against the Python reference).
    pub id: u32,
    /// Start offset (code points, inclusive).
    pub start: usize,
    /// End offset (code points, exclusive).
    pub end: usize,
    /// Per head, in the order of [`Tagged::heads`]: P(O), P(B), P(I).
    pub probs: Vec<[f32; 3]>,
}

impl Token {
    /// A token of `start..end` with the probabilities `probs`.
    #[must_use]
    pub fn new(id: u32, start: usize, end: usize, probs: Vec<[f32; 3]>) -> Token {
        Token { id, start, end, probs }
    }
}

/// What an [`Entity`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum EntityKind {
    /// A person (`PERSON`), from given and family names.
    Person,
    /// An organisation ([`ORGANIZATION`]).
    Organization,
    /// A place (`LOCATION`): decoded and scored, never reported as a match.
    Location,
}

impl EntityKind {
    /// The entity type: `PERSON`, `ORGANIZATION` or `LOCATION`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            EntityKind::Person => crate::detectors::person::PERSON,
            EntityKind::Organization => ORGANIZATION,
            EntityKind::Location => "LOCATION",
        }
    }
}

/// A part of a person's name in an [`Entity`]: code-point offsets and given or family.
pub type Part = crate::detectors::NamePart;

/// A decoded entity: a person (with its given and family parts), an organisation or a place.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Entity {
    /// Start offset (code points, inclusive).
    pub start: usize,
    /// End offset (code points, exclusive).
    pub end: usize,
    /// What it names.
    pub kind: EntityKind,
    /// Its score: the mean `1 - P(O)` of its tokens; a person's is its best part's.
    pub score: f64,
    /// A person's given and family names, in text order; empty otherwise.
    pub parts: Vec<Part>,
}

/// The span thresholds of the name tagger in one mode: the least score a person or an organisation needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NerThresholds {
    /// A person (scored by its best part).
    pub person: f64,
    /// An organisation.
    pub org: f64,
}

impl NerThresholds {
    /// The engine's thresholds of `mode` when neither the builder nor the model's configuration sets them: Full
    /// 0.80 (person) and 0.85 (organisation). None in Fast mode.
    #[must_use]
    pub const fn fallback(mode: Mode) -> Option<NerThresholds> {
        match mode {
            Mode::Fast => None,
            Mode::Full => Some(NerThresholds { person: 0.80, org: 0.85 }),
        }
    }

    /// Whether both thresholds are probabilities: in [0, 1], not NaN.
    #[must_use]
    pub fn is_valid(self) -> bool {
        (0.0..=1.0).contains(&self.person) && (0.0..=1.0).contains(&self.org)
    }

    /// The threshold of `kind` (None for places, which are never kept).
    #[must_use]
    pub const fn of(self, kind: EntityKind) -> Option<f64> {
        match kind {
            EntityKind::Person => Some(self.person),
            EntityKind::Organization => Some(self.org),
            EntityKind::Location => None,
        }
    }
}

/// What the name finder reports in a text, and at which thresholds.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the WebAssembly build has no name finder"))]
pub(crate) struct Settings {
    pub(crate) thresholds: NerThresholds,
    /// Report people (`PERSON`); organisations (`ORGANIZATION`) are always reported.
    pub(crate) persons: bool,
}

/// Whether Full mode runs the name tagger.
///
/// The default is `Auto`: Full mode runs the tagger whenever its model has one, and a schema 1 model, which has
/// none, runs the judge alone. Fast mode never runs it.
///
/// Parses from and displays as its lower-case name (`"auto"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NamesModel {
    /// When the judge's model (or the builder) has a tagger (the default); with a model that has none, Full
    /// mode runs the judge alone.
    #[default]
    Auto,
    /// Always: a model without a tagger fails [`Redactor::try_warm_up`](crate::Redactor::try_warm_up) and every
    /// call of Full mode.
    Always,
    /// Never: people's names come from the rules alone, and organisations from the rules' finder.
    Off,
}

impl NamesModel {
    /// The lower-case name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            NamesModel::Auto => "auto",
            NamesModel::Always => "always",
            NamesModel::Off => "off",
        }
    }

    /// The setting named `name`: `"auto"`, `"always"` or `"off"`, as the bindings and the CLI spell it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<NamesModel> {
        match name {
            "auto" => Some(NamesModel::Auto),
            "always" => Some(NamesModel::Always),
            "off" => Some(NamesModel::Off),
            _ => None,
        }
    }
}

impl fmt::Display for NamesModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The token tagger behind the name finder of Full mode.
///
/// With the `model` feature, `openanonymizer_model::Classifier` implements it for a model whose configuration has
/// a tagger (schema 2); tests and embedders may supply their own.
pub trait Tagger: Send + Sync + fmt::Debug {
    /// The probabilities of every token of `text`, the text the engine reads (its digits in ASCII, offsets
    /// unchanged).
    ///
    /// # Errors
    /// [`Error::Judge`] when the model cannot tag the text.
    fn tag(&self, text: &str) -> Result<Tagged, Error>;

    /// The threshold this tagger was calibrated for, for `kind` in `mode`; None leaves the engine's own
    /// ([`NerThresholds::fallback`]).
    fn threshold(&self, _mode: Mode, _kind: EntityKind) -> Option<f64> {
        None
    }

    /// Load whatever the tagger loads on first use, now. The default does nothing.
    ///
    /// # Errors
    /// [`Error::Judge`] when it cannot be loaded.
    fn warm_up(&self) -> Result<(), Error> {
        Ok(())
    }
}

#[cfg(feature = "model")]
impl Tagger for openanonymizer_model::Classifier {
    fn tag(&self, text: &str) -> Result<Tagged, Error> {
        let config = self.config().tagger.as_ref().ok_or_else(|| Error::Judge {
            message: "the judge model has no tagger (it needs schema 2 with a \"tagger\" block in config.json)"
                .to_owned(),
        })?;
        let tagged =
            openanonymizer_model::Classifier::tag(self, text).map_err(|e| Error::Judge { message: e.to_string() })?;
        let tokens = tagged.tokens.into_iter().map(|t| Token::new(t.id, t.start, t.end, t.probs)).collect();
        Ok(Tagged {
            heads: config.heads.clone(),
            emit: config.emit.clone(),
            tokens,
            windows: tagged.windows,
            complete: tagged.complete,
        })
    }

    fn threshold(&self, mode: Mode, kind: EntityKind) -> Option<f64> {
        let t = &self.config().tagger.as_ref()?.thresholds;
        let m = match mode {
            // `strict` is the key Full mode's thresholds have in the published model's config.json (Full mode was
            // called Strict when the model was published); it stays, so the model need not be re-uploaded.
            Mode::Full => t.strict,
            Mode::Fast => return None,
        };
        match kind {
            EntityKind::Person => m.person,
            EntityKind::Organization => m.org,
            EntityKind::Location => None,
        }
    }

    fn warm_up(&self) -> Result<(), Error> {
        self.load().map_err(|e| Error::Judge { message: e.to_string() })
    }
}

#[cfg(test)]
mod tests;
