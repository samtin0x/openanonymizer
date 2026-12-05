//! Surrogate entries of a mapping, and writing them over each occurrence.
use super::{Form, Mapping};
use crate::engine::keyed::PlaceholderKey;
use crate::surrogate::{forms, render, Piece, Rule, SurrogateProfile};
use openanonymizer_stdnum::Date;

/// The options of surrogate naming.
#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct Surrogates<'a> {
    /// The caller's key; without one, the mapping's random key.
    pub(in crate::engine) key: Option<&'a PlaceholderKey>,
    /// The hex digits of a keyed placeholder that stands in where no surrogate is made.
    pub(in crate::engine) length: usize,
    pub(in crate::engine) profile: SurrogateProfile,
    pub(in crate::engine) today: Date,
}

/// The type an entry is kept under: the piece of a split value (`<TYPE>_CONT`) shares its value's entry when the
/// type has a surrogate rule, so both pieces come from one surrogate.
pub(in crate::engine) fn family_kind(kind: &str) -> &str {
    match kind.strip_suffix("_CONT") {
        Some(base) if Rule::of(base).is_some() => base,
        _ => kind,
    }
}

impl Mapping {
    /// Record the values of a call before any surrogate is drawn, so no surrogate equals an original of the call,
    /// wherever in the text it occurs.
    pub(in crate::engine) fn note_originals<'v>(&mut self, values: impl IntoIterator<Item = (&'v str, &'v str)>) {
        for (kind, value) in values {
            self.originals.extend(forms(kind, value));
        }
    }

    /// The replacement of a new (`kind`, `value`): a surrogate that equals neither the value, another surrogate nor
    /// any original of the mapping (compared by [`forms`]), else a placeholder.
    pub(super) fn surrogate(&self, kind: &str, value: &str, s: &Surrogates<'_>) -> (String, Form) {
        let fallback = || match s.key {
            Some(key) => (self.keyed(kind, value, key, s.length), Form::Placeholder),
            None => (self.numbered(kind), Form::Placeholder),
        };
        let (Some(rule), Some(key)) = (Rule::of(kind), s.key.or(self.random_key.as_ref())) else {
            return fallback();
        };
        let original = forms(kind, value);
        let free = |candidate: &str| {
            forms(kind, candidate)
                .iter()
                .all(|c| !original.contains(c) && !self.by_compact.contains_key(c) && !self.originals.contains(c))
        };
        match rule.surrogate(key, s.profile, s.today, value, free) {
            Some(c) if rule.generalises() => (c, Form::Generalised),
            Some(c) => (c, Form::Surrogate),
            None => fallback(),
        }
    }

    /// The replacement of entry `i` as written over `raw`, an occurrence of type `kind`: a placeholder as it is, a
    /// surrogate in the occurrence's layout.
    pub(in crate::engine) fn written(&self, i: usize, kind: &str, raw: &str) -> String {
        let e = &self.entries[i];
        let rule = Rule::of(&e.kind).filter(|_| e.form != Form::Placeholder);
        match rule {
            Some(rule) => {
                let piece = if kind.ends_with("_CONT") { Piece::Tail } else { Piece::Head };
                render(rule.render(), raw, &e.value, &e.placeholder, piece)
            }
            None => e.placeholder.clone(),
        }
    }
}
