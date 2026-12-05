//! `Match`: one finding, with code-point offsets, and the `Reason` behind it.
use serde::Serialize;
use std::fmt;

/// Why a span was reported: the kind of evidence behind it.
///
/// Serialises (and displays) as the lower-case name, e.g. `"checksum"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Reason {
    /// A checksum or check digit validated the value.
    Checksum,
    /// A nearby label or cue (no checksum).
    Context,
    /// A pattern that is specific on its own (e-mail addresses, prefixed tokens).
    Pattern,
    /// A postal address.
    Address,
    /// A structured credential (PEM block, connection string, key=value secret).
    Structured,
    /// The value has the shape of an identifier but failed or has no checksum.
    Shape,
    /// A model decision (not produced by the rules engine).
    Model,
    /// Text the engine could not finish scanning (an `UNSCANNED` match): a backtracking rule stopped at its step
    /// limit, so the text may hold personal data that was not found.
    Limit,
}

impl Reason {
    /// The lower-case name, as in the JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Reason::Checksum => "checksum",
            Reason::Context => "context",
            Reason::Pattern => "pattern",
            Reason::Address => "address",
            Reason::Structured => "structured",
            Reason::Shape => "shape",
            Reason::Model => "model",
            Reason::Limit => "limit",
        }
    }

    /// Tie-break rank of overlapping spans of equal length: the more reliable evidence wins.
    pub(crate) const fn priority(self) -> i32 {
        match self {
            Reason::Limit => 6,
            Reason::Structured => 5,
            Reason::Address => 4,
            Reason::Pattern => 3,
            Reason::Checksum => 2,
            Reason::Shape | Reason::Model => 1,
            Reason::Context => 0,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which part of a person's name a [`NamePart`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NamePartKind {
    /// A given (first) name.
    Given,
    /// A family name (surname).
    Family,
}

impl NamePartKind {
    /// The lower-case name, as in the JSON output: `"given"` or `"family"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            NamePartKind::Given => "given",
            NamePartKind::Family => "family",
        }
    }
}

/// A given or family name inside a `PERSON` match, with code-point offsets into the input.
///
/// Serialises as `[start, end, "given" | "family"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NamePart {
    /// Start offset (code points, inclusive).
    pub start: usize,
    /// End offset (code points, exclusive).
    pub end: usize,
    /// Given or family name.
    pub kind: NamePartKind,
}

impl Serialize for NamePart {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (self.start, self.end, self.kind.as_str()).serialize(s)
    }
}

/// One finding: a span of the input in Unicode code points, its type and its normalised value.
///
/// Its `Serialize` impl gives `{start, end, type, value, reason}`, and `parts` when there are any; it is not the
/// cross-binding format of [`Redactor::redact_text_json`](crate::Redactor::redact_text_json), which adds byte
/// offsets and the placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Match {
    /// Start offset (code points, inclusive).
    pub start: usize,
    /// End offset (code points, exclusive).
    pub end: usize,
    /// The entity type, e.g. `EMAIL`, `IBAN`, `ES_DNI`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The normalised value (e.g. without separators).
    pub value: String,
    /// The kind of evidence behind the finding.
    pub reason: Reason,
    /// The given and family names of a `PERSON` match of the name tagger (Full mode), in text
    /// order; empty for every other match. Not in the WebAssembly build, which has no name tagger.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<NamePart>,
}

impl Match {
    /// A finding of type `kind` at `start..end` (code points).
    #[must_use]
    pub fn new(start: usize, end: usize, kind: impl Into<String>, value: impl Into<String>, reason: Reason) -> Match {
        Match {
            start,
            end,
            kind: kind.into(),
            value: value.into(),
            reason,
            #[cfg(not(target_arch = "wasm32"))]
            parts: vec![],
        }
    }

    /// This match with the name parts `parts`.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn with_parts(mut self, parts: Vec<NamePart>) -> Match {
        self.parts = parts;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Reason; 8] = [
        Reason::Checksum,
        Reason::Context,
        Reason::Pattern,
        Reason::Address,
        Reason::Structured,
        Reason::Shape,
        Reason::Model,
        Reason::Limit,
    ];

    #[test]
    fn reason_names_are_the_output_strings() {
        let names: Vec<&str> = ALL.iter().map(|r| r.as_str()).collect();
        assert_eq!(names, ["checksum", "context", "pattern", "address", "structured", "shape", "model", "limit"]);
        for r in ALL {
            assert_eq!(r.to_string(), r.as_str());
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{}\"", r.as_str()));
        }
    }

    #[test]
    fn reason_priority_orders_the_evidence() {
        use Reason::*;
        let order = [Limit, Structured, Address, Pattern, Checksum, Shape, Context];
        for w in order.windows(2) {
            assert!(w[0].priority() > w[1].priority(), "{} must outrank {}", w[0], w[1]);
        }
        assert_eq!(Model.priority(), Shape.priority());
    }

    #[test]
    fn match_serialises_with_a_type_field() {
        let m = Match::new(3, 12, "ES_DNI", "48213067F", Reason::Checksum);
        assert_eq!(
            serde_json::to_string(&m).unwrap(),
            r#"{"start":3,"end":12,"type":"ES_DNI","value":"48213067F","reason":"checksum"}"#
        );
    }

    #[test]
    fn name_parts_serialise_as_triples_and_only_when_present() {
        let given = NamePart { start: 0, end: 5, kind: NamePartKind::Given };
        let family = NamePart { start: 6, end: 11, kind: NamePartKind::Family };
        let m = Match::new(0, 11, "PERSON", "Chris Okeke", Reason::Model).with_parts(vec![given, family]);
        assert_eq!(
            serde_json::to_string(&m).unwrap(),
            r#"{"start":0,"end":11,"type":"PERSON","value":"Chris Okeke","reason":"model","parts":[[0,5,"given"],[6,11,"family"]]}"#
        );
    }
}
