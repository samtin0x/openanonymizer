//! The word lists of the address finder (`rules/address.toml`, `[words]`) and the sets derived from them.
use crate::matching::hash::{FxMap, FxSet};
use crate::rules;
use std::collections::HashMap;
use std::sync::LazyLock;

/// A word list of `rules/address.toml`.
type Words = LazyLock<FxSet<String>>;

/// The word list `key` of `rules/address.toml`.
fn set(key: &str) -> FxSet<String> {
    rules::set(&format!("address.{key}")).into_iter().collect()
}

macro_rules! words {
    ($key:literal) => {
        LazyLock::new(|| set($key))
    };
}

/// The street types written before the name.
pub(super) struct PrefixTypes {
    /// Folded type -> also valid in lower case.
    pub lower_ok: FxMap<String, bool>,
    /// Types that are street types only as an abbreviation with its period ("av.", "boul.").
    pub dot_only: FxSet<String>,
    /// Types of the languages whose street name is a capitalised proper noun right after the type.
    pub cap_name: FxSet<String>,
    /// The letters of each ASCII type of 5 or more letters, sorted: a word with the same letters is the type with
    /// two letters swapped.
    anagrams: FxSet<String>,
}

pub(super) static PREFIX: LazyLock<PrefixTypes> = LazyLock::new(|| {
    let by_lang: HashMap<String, Vec<String>> = rules::words("address.prefix_types");
    let cap_langs = set("cap_name_languages");
    let mut p = PrefixTypes {
        lower_ok: FxMap::default(),
        dot_only: FxSet::default(),
        cap_name: FxSet::default(),
        anagrams: FxSet::default(),
    };
    for (lang, list) in &by_lang {
        for word in list {
            let lower = word.ends_with('*');
            let mut t = word.trim_end_matches('*');
            if let Some(stripped) = t.strip_suffix('.') {
                t = stripped;
                p.dot_only.insert(t.to_owned());
            }
            *p.lower_ok.entry(t.to_owned()).or_default() |= lower;
            if cap_langs.contains(lang) {
                p.cap_name.insert(t.to_owned());
            }
        }
    }
    p.anagrams =
        p.lower_ok.keys().filter(|w| w.chars().count() >= 5 && w.is_ascii()).map(|w| sorted_letters(w)).collect();
    p
});

/// The letters of `w` in code-point order.
fn sorted_letters(w: &str) -> String {
    let mut v: Vec<char> = w.chars().collect();
    v.sort_unstable();
    v.into_iter().collect()
}

/// Whether the folded word `low` has the letters of a street type of 5 or more letters (a typo: "aveniad").
pub(super) fn is_type_anagram(low: &str) -> bool {
    let n = low.len();
    if !low.is_ascii() || !(5..=32).contains(&n) {
        return false;
    }
    let mut buf = [0u8; 32];
    buf[..n].copy_from_slice(low.as_bytes());
    buf[..n].sort_unstable();
    std::str::from_utf8(&buf[..n]).is_ok_and(|s| PREFIX.anagrams.contains(s))
}

/// A street type written before the name (folded spelling).
pub(super) fn is_street_type(w: &str) -> bool {
    PREFIX.lower_ok.contains_key(w)
}

/// A prefix type that is also valid in lower case.
pub(super) fn prefix_lower_ok(w: &str) -> bool {
    PREFIX.lower_ok.get(w).copied().unwrap_or(false)
}

/// The street types written before or after the name.
static STREET_WORDS: Words = LazyLock::new(|| PREFIX.lower_ok.keys().chain(SUFFIX.iter()).cloned().collect());

/// A street type, written before or after the name (folded spelling).
pub(super) fn is_street_word(w: &str) -> bool {
    STREET_WORDS.contains(w)
}

/// The street words written after the name, without their periods.
pub(super) static SUFFIX: Words = LazyLock::new(|| {
    let mut s = FxSet::default();
    for key in ["suffix_words", "suffix_case_forms"] {
        s.extend(set(key).iter().map(|w| w.trim_end_matches('.').to_owned()));
    }
    s
});

pub(super) static GLUED_WEAK: Words = words!("glued_weak");
pub(super) static SUFFIX_WEAK: Words = words!("suffix_weak");
pub(super) static SLAVIC_LOCATIVE: Words = words!("slavic_locative");
pub(super) static ARTICLES: Words = words!("articles");
pub(super) static GENITIVE_TYPES: Words = words!("genitive_types");
pub(super) static USPS_WEAK: Words = words!("usps_weak");
pub(super) static SUFFIX_LOWER: Words = words!("suffix_lower");
pub(super) static ABBR_LOWER_ONLY: Words = words!("abbr_lower_only");
pub(super) static R2_LOWER_ONLY: Words = words!("r2_lower_only");
pub(super) static ABBR_WEAK: Words = words!("abbr_weak");
pub(super) static PREFIX_WEAK: Words = words!("prefix_weak");
pub(super) static USPS: Words = words!("usps");
pub(super) static PARTICLES: Words = words!("particles");
pub(super) static UNIT_WORDS: Words = words!("unit_words");
pub(super) static HOUSE_MARKERS: Words = words!("house_markers");
pub(super) static STOP: Words = words!("stop");
pub(super) static COUNT_WORDS: Words = words!("count_words");
pub(super) static UNIT_FLOOR: Words = words!("unit_floor");
pub(super) static TR_SUFFIX: Words = words!("tr_suffix");
pub(super) static LOWER_NAMED: Words = words!("lower_named");
pub(super) static CLOCK: Words = words!("clock");
pub(super) static WEAK_PREPS: Words = words!("weak_preps");
pub(super) static STREET_PREPS: Words = words!("street_preps");
pub(super) static STREET_WORD_PREPS: Words = words!("street_word_preps");
pub(super) static EXCL_PREV: Words = words!("excl_prev");
pub(super) static EXCL_LABEL: Words = words!("excl_label");
pub(super) static TYPED_LABELS: Words = words!("typed_labels");
pub(super) static PLACEHOLDERS: Words = words!("placeholders");
pub(super) static STRONG_KEYS: Words = words!("strong_keys");
pub(super) static WEAK_KEYS: Words = words!("weak_keys");
pub(super) static HOUSE_KEYS: Words = words!("house_keys");
pub(super) static WHOLE_KEYS: Words = words!("whole_keys");
pub(super) static REGION_KEYS: Words = words!("region_keys");
pub(super) static UNIT_KEYS: Words = words!("unit_keys");
pub(super) static STREET_KEYS: Words = words!("street_keys");
pub(super) static STREET_NAME_KEYS: Words = words!("street_name_keys");
pub(super) static NULL_VALUES: Words = words!("null");
pub(super) static POSTAL_KEYS: Words = words!("postal_keys");

/// Substrings: a label word or the word before it that holds one of these is not a postal address label.
pub(super) static EXCL_WORD: LazyLock<Vec<String>> = LazyLock::new(|| rules::words("address.excl_word"));
/// Substrings near a CJK / Korean / Thai label that make it an e-mail, IP, web or wallet address label.
pub(super) static EXCL_CJK: LazyLock<Vec<String>> = LazyLock::new(|| rules::words("address.excl_cjk"));
/// Key endings that make a key hold a whole address ("`home_address`", "lieferadresse").
pub(super) static WHOLE_SUFFIX: LazyLock<Vec<String>> = LazyLock::new(|| rules::words("address.whole_suffix"));
/// Thai administrative words; an address match needs two of them.
pub(super) static TH_ADMIN: LazyLock<Vec<String>> = LazyLock::new(|| rules::words("address.th_admin"));

/// The phrases that introduce an address ("wohnhaft in", "bosatt på", "по адресу"), by first word.
pub(super) struct Phrases {
    by_first: FxMap<String, Vec<Vec<char>>>,
    /// For a first word that starts with an ASCII byte: bit `n` is set when some first word with that byte is `n`
    /// bytes long. Most words of a text fail this test, so they need no lookup.
    ascii_lengths: [u32; 128],
}

impl Phrases {
    /// The phrases whose first word is `word`, longest first.
    pub(super) fn starting_with(&self, word: &str) -> Option<&[Vec<char>]> {
        let first = *word.as_bytes().first()?;
        if first < 128 && (word.len() >= 32 || self.ascii_lengths[usize::from(first)] & (1 << word.len()) == 0) {
            return None;
        }
        self.by_first.get(word).map(Vec::as_slice)
    }
}

pub(super) static PHRASES: LazyLock<Phrases> = LazyLock::new(|| {
    let mut all: Vec<String> = rules::words("address.preps");
    all.sort_by_key(|p| std::cmp::Reverse(p.chars().count()));
    let mut p = Phrases { by_first: FxMap::default(), ascii_lengths: [0; 128] };
    for phrase in all {
        let first = phrase.split(' ').next().unwrap_or_default().to_owned();
        if let Some(&b) = first.as_bytes().first().filter(|b| b.is_ascii()) {
            assert!(first.len() < 32, "a phrase's first word is shorter than 32 bytes");
            p.ascii_lengths[usize::from(b)] |= 1 << first.len();
        }
        p.by_first.entry(first).or_default().push(phrase.chars().collect());
    }
    p
});

/// Every word that abbreviates a street, unit or house-number word.
pub(super) static ABBREV: Words = LazyLock::new(|| {
    let mut s = set("abbrev_extra");
    s.extend(UNIT_WORDS.iter().cloned());
    s.extend(PREFIX.lower_ok.keys().cloned());
    s.extend(SUFFIX.iter().cloned());
    s.extend(HOUSE_MARKERS.iter().cloned());
    s
});

/// Lower-case words that may stand in an address without making it prose.
pub(super) static PROSE_OK: Words = LazyLock::new(|| {
    let mut s: FxSet<String> = PARTICLES.iter().cloned().collect();
    s.extend(UNIT_WORDS.iter().cloned());
    s.extend(SUFFIX.iter().cloned());
    s.extend(PREFIX.lower_ok.keys().cloned());
    s
});

/// A character set given as a string of `rules/address.toml`.
pub(super) struct Chars(LazyLock<Vec<char>>);

impl Chars {
    /// Whether `c` is in the set.
    pub(super) fn has(&self, c: char) -> bool {
        self.0.contains(&c)
    }
}

macro_rules! chars {
    ($key:literal) => {
        Chars(LazyLock::new(|| rules::words::<String>(concat!("address.", $key)).chars().collect()))
    };
}

/// Hebrew one-letter prefixes glued to a word (in, to, the, and, from, that).
pub(super) static HE_PREFIX: Chars = chars!("he_prefix");
/// Characters that end a CJK place name: particles, punctuation, spaces.
pub(super) static CJK_STOP: Chars = chars!("cjk_stop");
/// CJK region markers (province, prefecture, city, district).
pub(super) static CJK_REGION: Chars = chars!("cjk_region");
/// CJK locality markers (region to street).
pub(super) static CJK_LOCAL: Chars = chars!("cjk_local");
/// Every CJK address marker (locality, street, block, number, floor, room).
pub(super) static CJK_MARK: Chars = chars!("cjk_mark");
