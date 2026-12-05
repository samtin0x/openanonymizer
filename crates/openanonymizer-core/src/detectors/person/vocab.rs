//! The word lists of the person finders (`rules/person.toml`), folded once on first use.
use crate::detectors::words::folded;
pub(crate) use crate::detectors::words::{fold_into, fold_prefix, fold_word, Words};
use crate::matching::hash::FxSet;
use crate::rules;
use std::sync::LazyLock;

/// Every word list of `rules/person.toml`.
#[derive(Debug)]
pub(crate) struct Vocab {
    /// The first words of a greeting ("dear", "hola", "sehr geehrte").
    pub greetings: Words,
    /// Times of day inside a greeting ("Guten Morgen"): never a name.
    pub greeting_times: Words,
    /// Titles and forms of address before a name.
    pub honorifics: Words,
    /// Collective, role and office addressees ("Dear Customer", "Liebe Kolleginnen").
    pub addressees: Words,
    /// Possessive determiners ("Your", "Ihr", "Votre"): a name never starts with one.
    pub possessives: Words,
    /// Letter closings, folded, longest first.
    pub closings: Phrases,
    /// Lower-case name particles ("van", "de", "bin").
    pub particles: Words,
    /// Job-title words: a title-case line of them is a role, not a name.
    pub job_words: Words,
    /// Event nouns ("festival", "parade").
    pub event_nouns: Words,
    /// Organisation nouns ("bank", "university", "support").
    pub org_nouns: Words,
    /// Department, office and team stems, also matched inside compounds.
    pub org_stems: Vec<String>,
    /// Legal forms of companies, without dots and spaces ("gmbh", "sl", "spzoo").
    pub legal_forms: Words,
    /// Departments and functions in scripts without spaces (営業, 总务, 영업).
    pub dept_cjk: Vec<String>,
    /// Endings of department names in scripts without spaces (部门, チーム, 팀).
    pub dept_cjk_suffixes: Vec<String>,
    /// Placeholders and empty-form values ("n/a", "unknown", "xxx").
    pub placeholders: Words,
    /// Specimen names of forms and examples ("Max Mustermann", "Jan Kowalski").
    pub specimens: Words,
    /// Speakers that are roles, not names ("Agent", "Customer", "Q").
    pub speaker_roles: Words,
    /// Role and office nouns inside runs of scripts without spaces (担当, 팀장).
    pub cjk_roles: Vec<String>,
    /// Everyday replies in scripts without spaces (你好, はい, 네).
    pub cjk_replies: Vec<String>,
    /// Nouns that make a "... name" label about a thing ("product", "Firmen", "street").
    pub thing_nouns: Words,
    /// The same, in scripts without spaces (会社, 产品, 회사).
    pub thing_cjk: Vec<String>,
    /// Keys of records about things ("price", "category", "cuisine"): a bare name among them is a thing's name.
    pub thing_keys: Words,
    /// Statistics words ("median", "average"): a field about a population, not a person.
    pub stats_nouns: Words,
    /// The same, in scripts without spaces (平均, 합계).
    pub stats_cjk: Vec<String>,
    /// A bare "name" label word, with no first/last/full qualifier.
    pub bare_name: Words,
    /// Words that may stand with a bare "name" label word in a person's name label ("first", "full", "your").
    pub name_qualifiers: Words,
    /// Labels that do not say what their value is (subject, notes, status, to, from).
    pub generic_labels: Words,
    /// E-mail header labels other than the sender and recipients (subject, date, sent).
    pub header_labels: Words,
    /// The words of a code or log key that names a person ("name", "nom", "nimi").
    pub name_keys: Vec<String>,
    /// Parts of table column names that hold a person's data (e-mail, phone, birth, surname...).
    pub person_columns: Vec<String>,
    /// The entity types of personal identifiers: one in the text means it is about a person.
    pub personal_ids: FxSet<String>,
}

fn sequences(id: &str) -> Vec<Vec<String>> {
    let mut v: Vec<Vec<String>> = rules::words::<Vec<String>>(id)
        .iter()
        .map(|p| p.split_whitespace().map(fold_word).collect::<Vec<_>>())
        .filter(|p| !p.is_empty())
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.len()));
    v
}

/// Folded phrases, longest first, indexed by their first character.
#[derive(Debug, Default)]
pub(crate) struct Phrases {
    pub all: Vec<Vec<char>>,
    by_first: crate::matching::hash::FxMap<char, Vec<usize>>,
}

impl Phrases {
    /// The phrases whose folded form starts like the folded `c`, longest first.
    pub(crate) fn starting(&self, c: char) -> impl Iterator<Item = &Vec<char>> {
        let first = folded(c).next().unwrap_or(c);
        self.by_first.get(&first).into_iter().flatten().map(|&i| &self.all[i])
    }
}

fn phrases(id: &str) -> Phrases {
    let mut all: Vec<Vec<char>> = sequences(id).into_iter().map(|p| p.join(" ").chars().collect()).collect();
    all.sort_by_key(|p| std::cmp::Reverse(p.len()));
    all.dedup();
    let mut by_first: crate::matching::hash::FxMap<char, Vec<usize>> = crate::matching::hash::FxMap::default();
    for (i, p) in all.iter().enumerate() {
        by_first.entry(p[0]).or_default().push(i);
    }
    Phrases { all, by_first }
}

fn list(id: &str) -> Vec<String> {
    rules::words::<Vec<String>>(id).iter().map(|w| fold_word(w.trim())).filter(|w| !w.is_empty()).collect()
}

/// The word lists, loaded on first use.
pub(crate) static VOCAB: LazyLock<Vocab> = LazyLock::new(|| Vocab {
    greetings: Words::load_list("person.greetings"),
    greeting_times: Words::load_list("person.greeting_times"),
    honorifics: Words::load_list("person.honorifics"),
    addressees: Words::load_list("person.addressees"),
    possessives: Words::load_list("person.possessives"),
    closings: phrases("person.closings"),
    particles: Words::load_list("person.particles"),
    job_words: Words::load_list("person.job_words"),
    event_nouns: Words::load_list("person.event_nouns"),
    org_nouns: Words::load_list("person.org_nouns"),
    org_stems: list("person.org_stems"),
    legal_forms: Words::load_list("person.legal_forms"),
    dept_cjk: list("person.dept_cjk"),
    dept_cjk_suffixes: list("person.dept_cjk_suffixes"),
    placeholders: Words::load_list("person.placeholders"),
    specimens: Words::load_list("person.specimens"),
    speaker_roles: Words::load_list("person.speaker_roles"),
    cjk_roles: list("person.cjk_roles"),
    cjk_replies: list("person.cjk_replies"),
    thing_nouns: Words::load_list("person.thing_nouns"),
    thing_cjk: list("person.thing_cjk"),
    thing_keys: Words::load_list("person.thing_keys"),
    stats_nouns: Words::load_list("person.stats_nouns"),
    stats_cjk: list("person.stats_cjk"),
    bare_name: Words::load_list("person.bare_name"),
    name_qualifiers: Words::load_list("person.name_qualifiers"),
    generic_labels: Words::load_list("person.generic_labels"),
    header_labels: Words::load_list("person.header_labels"),
    name_keys: list("person.name_keys"),
    person_columns: list("person.person_columns"),
    personal_ids: rules::words::<Vec<String>>("person.personal_ids").into_iter().collect(),
});

/// The characters of `ch` as a string.
pub(super) fn collect(ch: &[char]) -> String {
    ch.iter().collect()
}

/// Whether `ch[a..b]` is all white space.
pub(super) fn blank(ch: &[char], a: usize, b: usize) -> bool {
    ch[a..b].iter().all(|c| c.is_whitespace())
}

/// The first position from `i` (at most `end`) that is not white space.
pub(super) fn skip_ws(ch: &[char], mut i: usize, end: usize) -> usize {
    while i < end && ch[i].is_whitespace() {
        i += 1;
    }
    i
}

/// A character of a word: a letter, a digit or `_`.
pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A character of a script written without spaces between words: Thai, Japanese kana, CJK ideographs, Hangul.
pub(crate) fn is_unspaced(c: char) -> bool {
    matches!(c, '\u{0E00}'..='\u{0E7F}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}')
}

/// A character of a script without letter case that the label lists match as substrings: Hebrew, Arabic,
/// Devanagari, Thai.
pub(crate) fn is_uncased_script(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{06FF}' | '\u{0900}'..='\u{097F}' | '\u{0E00}'..='\u{0E7F}')
}

/// A Han, kana or Hangul character: the scripts whose names are written as one run.
pub(crate) fn is_han(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}')
}

/// Whether a label term is matched as a substring: it holds a character of a script without spaces or case.
pub(crate) fn is_substring_term(s: &str) -> bool {
    s.chars().any(|c| is_unspaced(c) || is_uncased_script(c))
}

/// Whether `w` is non-empty and written only in a script without letter case.
pub(crate) fn uncased(w: &str) -> bool {
    !w.is_empty() && w.chars().all(is_uncased_script)
}

/// Whether some list entry occurs in `s`.
pub(crate) fn contains_any(s: &str, list: &[String]) -> bool {
    list.iter().any(|x| s.contains(x.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_list_loads() {
        let v = &*VOCAB;
        assert!(v.greetings.has("dear") && v.honorifics.has("dr.") && v.legal_forms.has("gmbh"));
        assert!(v.closings.all.iter().any(|c| c.iter().collect::<String>() == "kind regards"));
        assert!(v.personal_ids.contains("PASSPORT"));
    }
}
