//! The judge of Full mode: a model that confirms text shapes the rules left uncovered.
//!
//! After the rules, the judge looks at the candidates no rule match overlaps: digit runs
//! (a card-length run is a `CARD` candidate, a separated 7 to 15 digit run a `PHONE`, any other an `ID`),
//! letter-and-digit tokens (`ID`) and street names (`ADDRESS`). Each one is shown to a [`Scorer`] in its context
//! ([`judge_input`]), and those whose probability reaches the mode's [threshold](Mode::threshold) become matches
//! with reason [`Reason::Model`]. The judge never changes or removes a rule match and never adds a span that is not
//! a candidate.
//!
//! A model whose network also has a token tagger (schema 2) adds people's names and organisations that no rule or
//! judge match overlaps ([`ner`]).
use crate::detectors::{Match, Reason};
use crate::error::Error;
use crate::text::Text;
use std::fmt;
use std::str::FromStr;

mod candidates;
pub mod ner;
pub(crate) mod published;

use candidates::Candidate;

/// The environment variable that names the judge model directory when the builder is given none.
pub const JUDGE_DIR_ENV: &str = "OPENANONYMIZER_JUDGE_DIR";

/// Characters of context the judge sees on each side of a candidate.
pub const WINDOW: usize = 80;

/// How much a redactor masks.
///
/// Parses from and displays as its lower-case name (`"full"`). There are two modes; the former names `"precise"`
/// (now `"fast"`), `"strict"` and `"balanced"` (both now `"full"`) are refused with a message that names the new
/// one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Mode {
    /// The rules alone (the default). Nothing is loaded.
    #[default]
    Fast,
    /// The rules, then the judge model on the shapes they left uncovered, at probability 0.70, and its name tagger
    /// when the model has one ([`NamesModel`](ner::NamesModel)).
    Full,
}

impl Mode {
    /// The lower-case name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Mode::Fast => "fast",
            Mode::Full => "full",
        }
    }

    /// The probability at which the judge confirms a candidate; None in Fast mode, which has no judge.
    #[must_use]
    pub const fn threshold(self) -> Option<f64> {
        match self {
            Mode::Fast => None,
            Mode::Full => Some(0.70),
        }
    }

    /// Whether the mode runs the judge.
    #[must_use]
    pub const fn judges(self) -> bool {
        self.threshold().is_some()
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Mode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Mode, Error> {
        match s {
            "fast" => Ok(Mode::Fast),
            "full" => Ok(Mode::Full),
            _ => Err(Error::InvalidMode { value: s.to_owned() }),
        }
    }
}

/// The current name of a former mode name: `"precise"` is now `"fast"`, `"strict"` and `"balanced"` are now
/// `"full"`. None for any other name.
pub(crate) fn renamed_mode(former: &str) -> Option<&'static str> {
    match former {
        "precise" => Some(Mode::Fast.as_str()),
        "strict" | "balanced" => Some(Mode::Full.as_str()),
        _ => None,
    }
}

/// The model behind the judge: the probability that each input names a person's value.
///
/// An input is one candidate in its context, as [`judge_input`] writes it. With the `model` feature,
/// `openanonymizer_model::Classifier` implements it; tests and embedders may supply their own.
pub trait Scorer: Send + Sync + fmt::Debug {
    /// P(personal) for each input, in order: exactly one per input.
    ///
    /// # Errors
    /// [`Error::Judge`] when the model cannot score the batch.
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error>;

    /// Load whatever the scorer loads on first use, now ([`Redactor::try_warm_up`](crate::Redactor::try_warm_up)).
    /// The default does nothing.
    ///
    /// # Errors
    /// [`Error::Judge`] when it cannot be loaded.
    fn warm_up(&self) -> Result<(), Error> {
        Ok(())
    }
}

#[cfg(feature = "model")]
impl Scorer for openanonymizer_model::Classifier {
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error> {
        self.probabilities(inputs).map_err(|e| Error::Judge { message: e.to_string() })
    }

    fn warm_up(&self) -> Result<(), Error> {
        self.load().map_err(|e| Error::Judge { message: e.to_string() })
    }
}

/// A candidate the judge scored, with its probability.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct Scored {
    pub start: usize,
    pub end: usize,
    pub group: &'static str,
    pub probability: f32,
}

/// What the models of a judge mode scored in one text: the judge's candidates, and the name tagger's entities
/// before the thresholds.
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub judged: Vec<Scored>,
    /// Not in the WebAssembly build, which has no name tagger.
    #[cfg(not(target_arch = "wasm32"))]
    pub entities: Vec<ner::Entity>,
}

impl Detail {
    /// Record the name tagger's entities (the WebAssembly build has none to record).
    #[cfg_attr(target_arch = "wasm32", allow(clippy::unused_self, reason = "the other builds keep them"))]
    pub(crate) fn set_entities(&mut self, entities: Vec<ner::Entity>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.entities = entities;
        }
        #[cfg(target_arch = "wasm32")]
        drop(entities);
    }
}

/// The judge's input for the candidate `start..end` of `group`: the group, up to [`WINDOW`] characters before it,
/// the value in double brackets and up to [`WINDOW`] characters after it, each line break written as `" ⏎ "`.
#[must_use]
pub fn judge_input(text: &Text, start: usize, end: usize, group: &str) -> String {
    let context = |a: usize, b: usize| text.sub(a, b).replace('\n', " ⏎ ");
    let left = context(start.saturating_sub(WINDOW), start);
    let right = context(end, (end + WINDOW).min(text.len()));
    format!("{group}: {left}[[{}]]{right}", text.sub(start, end))
}

/// The matches the judge adds to the rule matches `taken` of `text`, and every candidate it scored.
///
/// # Errors
/// [`Error::Judge`] when the scorer fails or returns a probability count other than the candidate count.
pub(crate) fn judge(
    text: &Text,
    taken: &[Match],
    scorer: &dyn Scorer,
    threshold: f64,
) -> Result<(Vec<Match>, Vec<Scored>), Error> {
    let cands = candidates::candidates(text, taken);
    if cands.is_empty() {
        return Ok((vec![], vec![]));
    }
    let inputs: Vec<String> = cands.iter().map(|c| judge_input(text, c.start, c.end, c.group.as_str())).collect();
    let probs = scorer.score(&inputs)?;
    if probs.len() != cands.len() {
        return Err(Error::Judge {
            message: format!("the scorer returned {} probabilities for {} inputs", probs.len(), cands.len()),
        });
    }
    let confirmed = cands
        .iter()
        .zip(&probs)
        .filter(|(_, &p)| f64::from(p) >= threshold)
        .map(|(c, _)| model_match(text, c))
        .collect();
    let scored = cands
        .iter()
        .zip(probs)
        .map(|(c, probability)| Scored { start: c.start, end: c.end, group: c.group.as_str(), probability })
        .collect();
    Ok((confirmed, scored))
}

/// The match of a confirmed candidate: typed by its group, its value as written.
fn model_match(text: &Text, c: &Candidate) -> Match {
    Match::new(c.start, c.end, c.group.as_str(), text.sub(c.start, c.end), Reason::Model)
}

#[cfg(test)]
mod tests;
