//! The JSON results of a text: the full result of [`Redactor::redact_text_json`], which holds the original values,
//! and the values-free release of [`Redactor::redact_release_json`].
use super::{Analysis, Mapping, Redactor};
use crate::detectors::Match;
#[cfg(not(target_arch = "wasm32"))]
use crate::detectors::NamePart;
use crate::error::Error;
use crate::surrogate::{Replace, SURROGATE_VERSION};
use crate::text::Text;
use serde::Serialize;

#[derive(Serialize)]
struct JsonMatch<'a> {
    start: usize,
    end: usize,
    byte_start: usize,
    byte_end: usize,
    #[serde(rename = "type")]
    kind: &'a str,
    value: &'a str,
    reason: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement: Option<&'a str>,
    /// The given and family names of a `PERSON` of the name tagger; left out when empty (always in the
    /// WebAssembly build, which has no name tagger).
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip_serializing_if = "<[NamePart]>::is_empty")]
    parts: &'a [NamePart],
}

#[derive(Serialize)]
struct JsonOut<'a> {
    text: &'a str,
    matches: Vec<JsonMatch<'a>>,
    complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    surrogate_version: Option<&'static str>,
}

#[derive(Serialize)]
struct ReleaseItem<'a> {
    start: usize,
    end: usize,
    byte_start: usize,
    byte_end: usize,
    #[serde(rename = "type")]
    kind: &'a str,
    reason: &'a str,
    replacement: &'a str,
}

#[derive(Serialize)]
struct ReleaseOut<'a> {
    text: &'a str,
    replacements: Vec<ReleaseItem<'a>>,
    complete: bool,
    replace: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    surrogate_profile: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    surrogate_version: Option<&'static str>,
}

/// Where each replacement lies in the redacted text: (start, end) in code points and in UTF-8 bytes.
fn output_spans(t: &Text, matches: &[Match], replacements: &[String]) -> Vec<(usize, usize, usize, usize)> {
    let (mut chars, mut bytes, mut pos) = (0, 0, 0);
    let mut out = Vec::with_capacity(matches.len());
    for (m, r) in matches.iter().zip(replacements) {
        let gap = t.sub(pos, m.start);
        chars += gap.chars().count();
        bytes += gap.len();
        let (c0, b0) = (chars, bytes);
        chars += r.chars().count();
        bytes += r.len();
        out.push((c0, chars, b0, bytes));
        pos = m.end;
    }
    out
}

impl Redactor {
    /// The JSON every binding returns (byte-identical across bindings):
    /// `{"text": <redacted>, "matches": [{start, end, byte_start, byte_end, type, value, reason, placeholder}],
    /// "complete": <bool>}`. `start`/`end` are code points, `byte_start`/`byte_end` UTF-8 bytes into `text`;
    /// `complete` is [`Redaction::complete`](super::Redaction::complete). In surrogate mode each match has a
    /// `replacement` (as written in the text) instead of a `placeholder`, and the result ends with
    /// `"surrogate_version"`. A `PERSON` of the name tagger also has `parts`: `[[start, end, "given" | "family"],
    /// ...]` (code points in the original text). It holds the original values; [`Redactor::redact_release_json`]
    /// does not.
    ///
    /// # Errors
    /// As [`Redactor::redact_with`].
    ///
    /// # Panics
    /// Never: the output holds only strings, integers and booleans, which always serialise.
    pub fn redact_text_json(&self, text: &str) -> Result<String, Error> {
        let Analysis { matches, complete } = self.analyze(text)?;
        let (red, replacements) = self.replace_matches(text, &matches, &mut Mapping::new())?;
        let t = Text::new(text);
        let surrogate = self.replace == Replace::Surrogate;
        let out = JsonOut {
            text: &red,
            matches: matches
                .iter()
                .zip(&replacements)
                .map(|(m, r)| JsonMatch {
                    start: m.start,
                    end: m.end,
                    byte_start: t.byte(m.start),
                    byte_end: t.byte(m.end),
                    kind: &m.kind,
                    value: &m.value,
                    reason: m.reason.as_str(),
                    placeholder: (!surrogate).then_some(r.as_str()),
                    replacement: surrogate.then_some(r.as_str()),
                    #[cfg(not(target_arch = "wasm32"))]
                    parts: &m.parts,
                })
                .collect(),
            complete,
            surrogate_version: surrogate.then_some(SURROGATE_VERSION),
        };
        Ok(serde_json::to_string(&out).expect("serialising strings and integers cannot fail"))
    }

    /// The values-free release of `text`, with entries from (and added to) `mapping`, which keeps the originals:
    /// `{"text": <redacted>, "replacements": [{start, end, byte_start, byte_end, type, reason, replacement}],
    /// "complete": <bool>, "replace": <mode>}`, plus `"surrogate_profile"` and `"surrogate_version"` in surrogate
    /// mode. The offsets point into the redacted `text`. No original value is in it: store
    /// [`Mapping::to_json`] apart from it, under the custody of the key. The same, byte for byte, in every binding.
    ///
    /// ```
    /// use openanonymizer_core::{Mapping, Redactor};
    ///
    /// let mut mapping = Mapping::new();
    /// let release = Redactor::new().redact_release_json("Write to ana.example@example.org", &mut mapping)?;
    /// assert!(!release.contains("ana.example"));
    /// assert_eq!(mapping.value_of("<EMAIL_1>"), Some("ana.example@example.org"));
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// As [`Redactor::redact_with`].
    ///
    /// # Panics
    /// Never: the output holds only strings, integers and booleans, which always serialise.
    pub fn redact_release_json(&self, text: &str, mapping: &mut Mapping) -> Result<String, Error> {
        let red = self.redact_with(text, mapping)?;
        let spans = output_spans(&Text::new(text), &red.matches, &red.replacements);
        let surrogate = self.replace == Replace::Surrogate;
        let out = ReleaseOut {
            text: &red.text,
            replacements: red
                .matches
                .iter()
                .zip(&red.replacements)
                .zip(spans)
                .map(|((m, r), (start, end, byte_start, byte_end))| ReleaseItem {
                    start,
                    end,
                    byte_start,
                    byte_end,
                    kind: &m.kind,
                    reason: m.reason.as_str(),
                    replacement: r,
                })
                .collect(),
            complete: red.complete,
            replace: self.replace.as_str(),
            surrogate_profile: surrogate.then_some(self.surrogate_profile.as_str()),
            surrogate_version: surrogate.then_some(SURROGATE_VERSION),
        };
        Ok(serde_json::to_string(&out).expect("serialising strings and integers cannot fail"))
    }
}
