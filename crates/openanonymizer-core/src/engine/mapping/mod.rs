//! The mapping: (type, value) -> `<TYPE_n>`, `<TYPE_hex>` or a surrogate, and the replacement of matched spans.
use super::keyed::PlaceholderKey;
use crate::error::Error;
use crate::surrogate::{compact, forms, phone_forms};
use crate::text::Text;
use serde_json::json;
use std::collections::{HashMap, HashSet};

mod surrogate;

pub(super) use surrogate::{family_kind, Surrogates};

/// Deterministic replacement map: (type, value) -> `<TYPE_n>`, numbered per type in first-seen order, `<TYPE_hex>`
/// for a redactor with a [placeholder key](crate::RedactorBuilder::placeholder_key), or a surrogate for a redactor
/// in [surrogate mode](crate::Replace::Surrogate).
///
/// Share one `Mapping` across [`Redactor::redact_with`](crate::Redactor::redact_with) calls to give the same value
/// the same placeholder in every text of a conversation or document set. A value keeps the replacement it was
/// first given, whichever redactor gives it.
///
/// A mapping holds the original values: keep it apart from the redacted text it belongs to
/// ([`Mapping::to_json`]).
///
/// ```
/// use openanonymizer_core::{Mapping, Redactor};
///
/// let r = Redactor::new();
/// let mut m = Mapping::new();
/// let a = r.redact_with("Write to ana.example@example.org", &mut m)?;
/// let b = r.redact_with("Copy ana.example@example.org and bo@example.net", &mut m)?;
/// assert_eq!(a.text, "Write to <EMAIL_1>");
/// assert_eq!(b.text, "Copy <EMAIL_1> and <EMAIL_2>");
/// assert_eq!(m.value_of("<EMAIL_2>"), Some("bo@example.net"));
/// # Ok::<(), openanonymizer_core::Error>(())
/// ```
#[derive(Default, Clone, Debug)]
pub struct Mapping {
    /// type -> value -> index into `entries`
    index: HashMap<String, HashMap<String, usize>>,
    /// placeholders and surrogates -> index into `entries`
    by_placeholder: HashMap<String, usize>,
    /// the comparison forms of each surrogate (`surrogate::forms`) -> index into `entries`
    by_compact: HashMap<String, usize>,
    /// the comparison forms of every original value, in surrogate mode
    originals: HashSet<String>,
    entries: Vec<Owned>,
    /// The key of surrogates when the redactor has none: random, drawn once per mapping.
    random_key: Option<PlaceholderKey>,
}

#[derive(Clone, Debug)]
struct Owned {
    placeholder: String,
    kind: String,
    value: String,
    form: Form,
}

/// What an entry's replacement is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Placeholder,
    Surrogate,
    /// A generalised value (a year of birth, an age band): many values share it, so it does not map back.
    Generalised,
}

impl Form {
    fn as_str(self) -> &'static str {
        match self {
            Form::Placeholder => "placeholder",
            Form::Surrogate => "surrogate",
            Form::Generalised => "generalised",
        }
    }
}

/// How a mapping names a value it has not seen.
#[derive(Clone, Copy, Debug)]
pub(super) enum Naming<'a> {
    /// `<TYPE_n>`, numbered per type in first-seen order.
    Numbered,
    /// `<TYPE_hex>`, the first `length` hex digits of the keyed digest of the type and value.
    Keyed { key: &'a PlaceholderKey, length: usize },
    /// A surrogate where the type has a rule, else a placeholder.
    Surrogate(Surrogates<'a>),
}

/// One entry of a [`Mapping`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MappingEntry<'a> {
    /// The replacement: a placeholder, e.g. `<EMAIL_1>` (or `<EMAIL_3f9a0c41d2e7>` with a placeholder key), or in
    /// surrogate mode the surrogate as generated (each occurrence is written in its own layout).
    pub placeholder: &'a str,
    /// The entity type, e.g. `EMAIL`.
    pub kind: &'a str,
    /// The original (normalised) value.
    pub value: &'a str,
    /// Whether the replacement is a surrogate or a generalised value rather than a placeholder.
    pub surrogate: bool,
}

impl Mapping {
    /// An empty mapping.
    #[must_use]
    pub fn new() -> Mapping {
        Mapping::default()
    }

    /// The entry of (`kind`, `value`), named by `naming` the first time the pair is seen.
    pub(super) fn intern(&mut self, kind: &str, value: &str, naming: Naming<'_>) -> usize {
        let kind = match naming {
            Naming::Surrogate(_) => family_kind(kind),
            _ => kind,
        };
        if let Some(&i) = self.index.get(kind).and_then(|m| m.get(value)) {
            return i;
        }
        let (placeholder, form) = match naming {
            Naming::Numbered => (self.numbered(kind), Form::Placeholder),
            Naming::Keyed { key, length } => (self.keyed(kind, value, key, length), Form::Placeholder),
            Naming::Surrogate(s) => self.surrogate(kind, value, &s),
        };
        let i = self.entries.len();
        self.index.entry(kind.to_owned()).or_default().insert(value.to_owned(), i);
        match form {
            Form::Placeholder => {
                self.by_placeholder.insert(placeholder.clone(), i);
            }
            Form::Surrogate => {
                self.by_placeholder.insert(placeholder.clone(), i);
                for f in forms(kind, &placeholder) {
                    self.by_compact.entry(f).or_insert(i);
                }
            }
            Form::Generalised => {}
        }
        if matches!(naming, Naming::Surrogate(_)) {
            self.originals.extend(forms(kind, value));
        }
        self.entries.push(Owned { placeholder, kind: kind.to_owned(), value: value.to_owned(), form });
        i
    }

    /// The next `<KIND_n>`: placeholders are numbered per type, from the count of distinct values seen so far.
    fn numbered(&self, kind: &str) -> String {
        format!("<{kind}_{}>", self.index.get(kind).map_or(0, HashMap::len) + 1)
    }

    /// `<KIND_hex>` with the first `length` digits of the keyed digest, or the next longer prefix that no other
    /// entry holds: two values whose short tags collide still get distinct placeholders, the later one the longer.
    fn keyed(&self, kind: &str, value: &str, key: &PlaceholderKey, length: usize) -> String {
        let digest = key.digest_hex(kind, value);
        (length.min(digest.len())..=digest.len())
            .map(|n| format!("<{kind}_{}>", &digest[..n]))
            .find(|p| !self.by_placeholder.contains_key(p))
            .expect("distinct values with equal HMAC-SHA256 digests")
    }

    /// The placeholder of entry `i` (an index returned by `intern`).
    #[cfg(test)]
    pub(super) fn placeholder_at(&self, i: usize) -> &str {
        &self.entries[i].placeholder
    }

    /// Entry `i` (an index returned by `intern`).
    pub(super) fn entry_at(&self, i: usize) -> MappingEntry<'_> {
        entry(&self.entries[i])
    }

    /// The placeholder of (`kind`, `value`), allocating the next `<KIND_n>` the first time the pair is seen.
    pub fn placeholder(&mut self, kind: &str, value: &str) -> &str {
        let i = self.intern(kind, value, Naming::Numbered);
        &self.entries[i].placeholder
    }

    /// The value a placeholder or surrogate stands for. A surrogate matches as generated or as written in a text,
    /// with any separators and case (`+34 698 765 432` for `+34698765432`), a phone number also in another notation
    /// of the same number. A generalised value (a year of birth, an age band) stands for many values and matches
    /// none.
    #[must_use]
    pub fn value_of(&self, placeholder: &str) -> Option<&str> {
        let i = self
            .by_placeholder
            .get(placeholder)
            .or_else(|| self.by_compact.get(&compact(placeholder)))
            .or_else(|| phone_forms(placeholder).iter().find_map(|f| self.by_compact.get(f)))?;
        Some(self.entries[*i].value.as_str())
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entry has been made.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every entry, in first-seen order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = MappingEntry<'_>> {
        self.entries.iter().map(entry)
    }

    /// The mapping as JSON, the same in every binding: `{"entries": [{"type", "value", "replacement", "form"}]}`
    /// in first-seen order, `form` being `"placeholder"`, `"surrogate"` or `"generalised"`. It holds the original
    /// values: store it apart from the redacted text, under the same custody as the key.
    #[must_use]
    pub fn to_json(&self) -> String {
        let entries: Vec<_> = self
            .entries
            .iter()
            .map(|e| json!({"type": e.kind, "value": e.value, "replacement": e.placeholder, "form": e.form.as_str()}))
            .collect();
        json!({ "entries": entries }).to_string()
    }

    /// Draw the random key of a mapping's surrogates, unless it has one: `fill` writes 32 random bytes. On an error
    /// the mapping is unchanged.
    pub(super) fn ensure_random_key(&mut self, fill: impl FnOnce(&mut [u8]) -> Result<(), Error>) -> Result<(), Error> {
        if self.random_key.is_none() {
            let mut key = [0u8; 32];
            fill(&mut key)?;
            self.random_key = Some(PlaceholderKey::new(&key));
        }
        Ok(())
    }
}

fn entry(e: &Owned) -> MappingEntry<'_> {
    MappingEntry { placeholder: &e.placeholder, kind: &e.kind, value: &e.value, surrogate: e.form != Form::Placeholder }
}

/// Replaces spans (code points) by their replacements, skipping a span that overlaps an earlier one.
pub(super) fn apply(t: &Text, reps: &mut [(usize, usize, &str)]) -> String {
    reps.sort_unstable();
    let mut out = String::with_capacity(t.as_str().len());
    let mut pos = 0;
    for &(a, b, ph) in &*reps {
        if a < pos {
            continue;
        }
        out.push_str(t.sub(pos, a));
        out.push_str(ph);
        pos = b;
    }
    out.push_str(t.sub(pos, t.len()));
    out
}

#[cfg(test)]
mod tests;
