//! The label families: which kind of value a field label announces (a person's name, a role, a quasi-identifier,
//! a special category), from multilingual word lists of real form, letter and record conventions.
//!
//! A term is a word or phrase matched as whole words of the folded label; `term*` also matches longer words
//! (a stem), `=term` only a label that is the term alone, and a term in a script without spaces or letter case
//! matches anywhere in the label. In the inflected families a word of five letters or more also takes up to three
//! more letters (plurals, definite and case endings).
use super::vocab::{fold_word, is_substring_term, is_unspaced, VOCAB};
use crate::matching::hash::{FxMap, FxSet};
use crate::rules;
use aho_corasick::{AhoCorasick, MatchKind};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// A set of families, one bit each.
pub(crate) type Mask = u64;

/// What a family's label announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    /// A name field, a signature, a correspondent, a contact person, a workflow actor, attendees.
    Name,
    /// A role noun used as a label: patient, applicant, tenant, driver...
    Role,
    /// A quasi-identifier: the type suffix (`AGE`, `GENDER`...).
    Quasi,
    /// A special category of personal data (`HEALTH`, `RELIGION`...).
    Special,
}

/// One label family.
#[derive(Debug)]
pub(crate) struct Family {
    /// Its key in the rule file (`name_field`, `age`, `health`...).
    pub key: String,
    pub group: Group,
    /// The most words of any of its terms.
    pub max_words: usize,
}

/// A label, normalised for matching: camel case split, `_` and `-` as spaces, folded, cut into words.
#[derive(Debug, Default)]
pub(crate) struct Label {
    pub folded: String,
    pub words: Vec<String>,
}

/// The characters that separate the words of a label or a value.
pub(crate) fn is_word_break(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            ',' | '.'
                | ':'
                | ';'
                | '!'
                | '?'
                | '('
                | ')'
                | '"'
                | '\''
                | '«'
                | '»'
                | '“'
                | '”'
                | '„'
                | '['
                | ']'
                | '{'
                | '}'
                | '<'
                | '>'
                | '|'
                | '/'
        )
}

/// The words of `s` (split at [`is_word_break`]).
pub(crate) fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(is_word_break).filter(|w| !w.is_empty())
}

impl Label {
    pub(crate) fn new(raw: &str) -> Label {
        let mut spaced = String::with_capacity(raw.len() + 4);
        let mut prev = ' ';
        for c in raw.chars() {
            if c.is_ascii_uppercase() && prev.is_ascii_lowercase() {
                spaced.push(' ');
            }
            spaced.push(if c == '_' || c == '-' { ' ' } else { c });
            prev = c;
        }
        let folded = fold_word(&spaced);
        let words = words(&folded).map(str::to_owned).collect();
        Label { folded, words }
    }

    /// The words joined by single spaces.
    pub(crate) fn joined(&self) -> String {
        self.words.join(" ")
    }

    /// Whether the label holds a character of a script without spaces.
    pub(crate) fn unspaced(&self) -> bool {
        self.folded.chars().any(is_unspaced)
    }

    /// The label is mostly the family's term, not a sentence that happens to contain it.
    pub(crate) fn headed(&self, f: &Family) -> bool {
        if self.unspaced() && !self.folded.trim().contains(' ') {
            return self.folded.trim().chars().count() <= 12;
        }
        self.words.len() <= f.max_words + 3
    }
}

/// The compiled families.
#[derive(Debug)]
pub(crate) struct Labels {
    pub families: Vec<Family>,
    exact: FxMap<String, Mask>,
    phrases: FxMap<String, Mask>,
    /// Stems: the words before the last, the last word's prefix, and the families.
    stems: FxMap<char, Vec<(String, String, Mask)>>,
    inflected: FxMap<String, Mask>,
    substrings: Option<AhoCorasick>,
    substring_masks: Vec<Mask>,
    max_words: usize,
    /// The one-word terms of every family: a value that runs into one has reached the next field.
    pub words: FxSet<String>,
}

/// The families whose single words take inflection endings.
const INFLECTED: &[&str] = &["attendance"];

fn load_group(id: &str, group: Group, into: &mut Vec<(Family, Vec<String>)>) {
    for (key, terms) in rules::words::<BTreeMap<String, Vec<String>>>(id) {
        let max_words = terms.iter().map(|t| Label::new(t.trim_start_matches('=')).words.len()).max().unwrap_or(1);
        into.push((Family { key, group, max_words }, terms));
    }
}

impl Labels {
    fn build() -> Labels {
        let mut fams = vec![];
        load_group("person.name_labels", Group::Name, &mut fams);
        load_group("person.role_labels", Group::Role, &mut fams);
        load_group("quasi.labels", Group::Quasi, &mut fams);
        load_group("special.labels", Group::Special, &mut fams);
        assert!(fams.len() <= 64, "at most 64 label families");
        let mut l = Labels {
            families: vec![],
            exact: FxMap::default(),
            phrases: FxMap::default(),
            stems: FxMap::default(),
            inflected: FxMap::default(),
            substrings: None,
            substring_masks: vec![],
            max_words: 1,
            words: FxSet::default(),
        };
        let mut subs: Vec<String> = vec![];
        for (i, (fam, terms)) in fams.into_iter().enumerate() {
            let bit: Mask = 1 << i;
            let inflect = fam.group == Group::Role || INFLECTED.contains(&fam.key.as_str());
            for t in terms {
                l.add_term(t.trim(), bit, inflect, &mut subs);
            }
            l.families.push(fam);
        }
        for short in ["de", "a", "da", "do", "to", "an", "von", "od"] {
            l.words.remove(short);
        }
        l.substrings = AhoCorasick::builder().match_kind(MatchKind::Standard).build(&subs).ok();
        l
    }

    fn add_term(&mut self, t: &str, bit: Mask, inflect: bool, subs: &mut Vec<String>) {
        let bare = fold_word(t.trim_start_matches('='));
        if !bare.ends_with('*') && !bare.contains(' ') && bare.chars().count() >= 2 {
            self.words.insert(bare);
        }
        if let Some(exact) = t.strip_prefix('=') {
            *self.exact.entry(Label::new(exact).joined()).or_default() |= bit;
        } else if is_substring_term(t) {
            let f = fold_word(t.trim_end_matches('*'));
            match subs.iter().position(|s| *s == f) {
                Some(k) => self.substring_masks[k] |= bit,
                None => {
                    subs.push(f);
                    self.substring_masks.push(bit);
                }
            }
        } else if let Some(stem) = t.strip_suffix('*') {
            let mut words = Label::new(stem).words;
            let Some(last) = words.pop() else { return };
            let Some(first) = last.chars().next() else { return };
            self.stems.entry(first).or_default().push((words.join(" "), last, bit));
        } else {
            let label = Label::new(t);
            self.max_words = self.max_words.max(label.words.len());
            let joined = label.joined();
            if inflect && label.words.len() == 1 && joined.chars().count() >= 5 {
                *self.inflected.entry(joined.clone()).or_default() |= bit;
            }
            *self.phrases.entry(joined).or_default() |= bit;
        }
    }

    /// The families whose terms occur in `label`.
    pub(crate) fn matching(&self, label: &Label) -> Mask {
        let mut mask = self.exact.get(&label.joined()).copied().unwrap_or(0);
        let w = &label.words;
        let mut key = String::with_capacity(label.folded.len());
        for i in 0..w.len() {
            key.clear();
            for n in 0..self.max_words.min(w.len() - i) {
                if n > 0 {
                    key.push(' ');
                }
                key.push_str(&w[i + n]);
                if let Some(m) = self.phrases.get(&key) {
                    mask |= m;
                }
            }
            mask |= self.inflected_match(&w[i]);
            let first = w[i].chars().next().unwrap_or(' ');
            for (before, last, bit) in self.stems.get(&first).into_iter().flatten() {
                if w[i].starts_with(last.as_str()) && Self::ends_with_words(&w[..i], before) {
                    mask |= bit;
                }
            }
        }
        if let Some(ac) = &self.substrings {
            for m in ac.find_overlapping_iter(&label.folded) {
                mask |= self.substring_masks[m.pattern().as_usize()];
            }
        }
        mask
    }

    /// The inflected families a word belongs to: a term of five letters or more plus up to three letters.
    fn inflected_match(&self, word: &str) -> Mask {
        let ends: Vec<usize> = word.char_indices().map(|(i, _)| i).collect();
        let mut mask = 0;
        for cut in 1..=3usize.min(ends.len().saturating_sub(5)) {
            if let Some(m) = self.inflected.get(&word[..ends[ends.len() - cut]]) {
                mask |= m;
            }
        }
        mask
    }

    fn ends_with_words(words: &[String], phrase: &str) -> bool {
        if phrase.is_empty() {
            return true;
        }
        let need: Vec<&str> = phrase.split(' ').collect();
        words.len() >= need.len() && words[words.len() - need.len()..].iter().zip(&need).all(|(a, b)| a == b)
    }

    /// The families of `group`.
    pub(crate) fn group(&self, group: Group) -> Mask {
        self.families.iter().enumerate().filter(|(_, f)| f.group == group).fold(0, |m, (i, _)| m | 1 << i)
    }

    /// The family of bit `i`.
    pub(crate) fn family(&self, i: u32) -> &Family {
        &self.families[i as usize]
    }

    /// The bits of `mask` whose families head `label` (see [`Label::headed`]).
    pub(crate) fn headed(&self, label: &Label, mask: Mask) -> Mask {
        bits(mask).filter(|&i| label.headed(self.family(i))).fold(0, |m, i| m | 1 << i)
    }

    /// The bit of the family `key`.
    pub(crate) fn bit(&self, key: &str) -> Mask {
        self.families.iter().position(|f| f.key == key).map_or(0, |i| 1 << i)
    }
}

/// The set bits of `mask`, lowest first.
pub(crate) fn bits(mask: Mask) -> impl Iterator<Item = u32> {
    (0..64).filter(move |i| mask & (1 << i) != 0)
}

/// Every label family.
pub(crate) static LABELS: LazyLock<Labels> = LazyLock::new(Labels::build);

/// Whether `folded` is a one-word label term of some family.
pub(crate) fn label_word(folded: &str) -> bool {
    LABELS.words.contains(folded)
}

/// The family sets the finders test labels against.
#[derive(Debug)]
pub(crate) struct Masks {
    /// The name labels (name field, signature, correspondent, contact, workflow actor, attendees).
    pub name: Mask,
    /// The role labels (patient, tenant, driver...).
    pub role: Mask,
    pub quasi: Mask,
    pub special: Mask,
    pub correspondence: Mask,
    pub name_field: Mask,
    /// The labels whose one-word value is a name on its own: name field, signature, contact, attendees.
    pub strong: Mask,
    /// Role nouns: the role families, workflow actors and correspondents (sender, recipient).
    pub role_nouns: Mask,
    /// The table columns that make a table one of people.
    pub person_columns: Mask,
}

/// The family sets, computed once.
pub(crate) static MASKS: LazyLock<Masks> = LazyLock::new(|| {
    let l = &*LABELS;
    let role = l.group(Group::Role);
    let quasi = l.group(Group::Quasi);
    let bits = |keys: &[&str]| keys.iter().fold(0, |m, k| m | l.bit(k));
    Masks {
        name: l.group(Group::Name),
        role,
        quasi,
        special: l.group(Group::Special),
        correspondence: l.bit("correspondence"),
        name_field: l.bit("name_field"),
        strong: bits(&["name_field", "signature", "contact_person", "attendance"]),
        role_nouns: role | bits(&["workflow_actor", "sender_recipient"]),
        person_columns: role | quasi | bits(&["contact_person", "name_field", "signature"]),
    }
});

/// Whether the label is about a thing ("product name", "Firmenname", "회사 이름"), or names something with a bare
/// "name" word and a word that is neither a qualifier of a person's name nor a label term ("Portal name").
pub(crate) fn about_thing(label: &Label) -> bool {
    let v = &*VOCAB;
    if label.words.iter().any(|w| v.thing_nouns.has(w)) || super::vocab::contains_any(&label.folded, &v.thing_cjk) {
        return true;
    }
    label.words.len() > 1
        && label.words.iter().any(|w| v.bare_name.has(w))
        && label
            .words
            .iter()
            .any(|w| !v.bare_name.has(w) && !v.name_qualifiers.has(w) && LABELS.matching(&Label::new(w)) == 0)
}

/// Whether the label is about a population ("median age", "평균 연령", "% female").
pub(crate) fn about_statistics(label: &Label) -> bool {
    let v = &*VOCAB;
    label.words.iter().any(|w| v.stats_nouns.has(w))
        || label.folded.contains('%')
        || super::vocab::contains_any(&label.folded, &v.stats_cjk)
}

/// Whether the label is a bare "name" (no first, last or full qualifier).
pub(crate) fn bare_name(label: &Label) -> bool {
    let v = &*VOCAB;
    v.bare_name.has(label.folded.trim()) || (!label.words.is_empty() && label.words.iter().all(|w| v.bare_name.has(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(label: &str) -> Vec<&'static str> {
        bits(LABELS.matching(&Label::new(label))).map(|i| LABELS.family(i).key.as_str()).collect()
    }

    #[test]
    fn labels_match_their_families() {
        assert_eq!(keys("First name"), ["name_field"]);
        assert_eq!(keys("patientName"), ["name_field", "role_patient"]);
        assert!(keys("Vorname").contains(&"name_field"), "a stem");
        assert_eq!(keys("Diagnose"), ["health"]);
        assert_eq!(keys("氏名"), ["name_field"]);
        assert!(keys("To").contains(&"correspondence"), "an exact term");
        assert!(!keys("To do").contains(&"correspondence"), "an exact term is the whole label");
        assert!(keys("Witnesses").contains(&"role_legal_police"), "an inflected role");
    }

    #[test]
    fn statistics_and_thing_labels() {
        assert!(about_statistics(&Label::new("Median age")));
        assert!(about_thing(&Label::new("Product name")));
        assert!(!about_thing(&Label::new("Full name")));
        assert!(bare_name(&Label::new("Name")) && !bare_name(&Label::new("Last name")));
    }
}
