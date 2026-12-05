//! Words shared by the person, quasi-identifier and organisation finders: the folded form their word lists are
//! compared in, the folded word lists themselves, and the words of a text (split once per text).
use crate::matching::hash::FxSet;
use crate::rules;
use crate::text::fold::fold_char;
use std::sync::OnceLock;

/// The folded form the word lists are compared in: lower case without accents, with `ß`, `æ`, `œ` and `þ`
/// spelt out, and hyphens, underscores and apostrophes kept. Not inlined in WASM (nor [`fold_into`]): the finders
/// call them from many places, and each inlined copy makes the module larger.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn fold_word(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.extend(folded(c));
    }
    out
}

/// `buf` set to the [`fold_word`] form of `ch`, without a new allocation.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn fold_into(buf: &mut String, ch: &[char]) {
    buf.clear();
    for &c in ch {
        buf.extend(folded(c));
    }
}

/// The folded form of one character: one or two characters.
pub(crate) fn folded(c: char) -> impl Iterator<Item = char> {
    let (a, b) = match c {
        'ß' | 'ẞ' => ('s', Some('s')),
        'æ' | 'Æ' => ('a', Some('e')),
        'œ' | 'Œ' => ('o', Some('e')),
        'þ' | 'Þ' => ('t', Some('h')),
        '-' | '_' => (c, None),
        '’' | '`' => ('\'', None),
        _ => (fold_char(c), None),
    };
    std::iter::once(a).chain(b)
}

/// Where `target` (in [`fold_word`] form) ends if the folded text at `i` (before `end`) starts with it.
pub(crate) fn fold_prefix(ch: &[char], i: usize, end: usize, target: &[char]) -> Option<usize> {
    let (mut k, mut j) = (i, 0);
    while j < target.len() {
        if k >= end {
            return None;
        }
        for f in folded(ch[k]) {
            if target.get(j) != Some(&f) {
                return None;
            }
            j += 1;
        }
        k += 1;
    }
    Some(k)
}

/// A folded word list.
#[derive(Debug, Default)]
pub(crate) struct Words(FxSet<String>);

impl Words {
    /// The folded words of the list `id` (not inlined in WASM: each finder loads many lists).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn load_list(id: &str) -> Words {
        Words(rules::words::<Vec<String>>(id).iter().map(|w| fold_word(w.trim())).collect())
    }

    /// The words of several lists together.
    pub(crate) fn load_lists(ids: &[&str]) -> Words {
        let mut all = Words::default();
        for id in ids {
            all.0.extend(Words::load_list(id).0);
        }
        all
    }

    /// The words of a string separated by blanks (`names.given`).
    pub(crate) fn load_text(id: &str) -> Words {
        Words(rules::words::<String>(id).split_whitespace().map(fold_word).collect())
    }

    /// Whether `folded` (a word or phrase in [`fold_word`] form) is in the list. Not inlined in WASM: it is
    /// called from many places, and a copy of the hash lookup at each one only makes the module larger.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn has(&self, folded: &str) -> bool {
        self.0.contains(folded)
    }

    /// Whether the list holds the folded form of `raw`.
    pub(crate) fn has_raw(&self, raw: &str) -> bool {
        self.0.contains(&fold_word(raw))
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &String> {
        self.0.iter()
    }
}

/// A word of the text: a run of letters with `'`, `’` or `-` between letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tok {
    pub s: usize,
    pub e: usize,
}

/// The words of `ch`.
pub(crate) fn tokens(ch: &[char]) -> Vec<Tok> {
    let mut out = vec![];
    let n = ch.len();
    let mut i = 0;
    while i < n {
        if !ch[i].is_alphabetic() {
            i += 1;
            continue;
        }
        let s = i;
        i += 1;
        while i < n
            && (ch[i].is_alphabetic() || (matches!(ch[i], '\'' | '’' | '-') && i + 1 < n && ch[i + 1].is_alphabetic()))
        {
            i += 1;
        }
        out.push(Tok { s, e: i });
    }
    out
}

/// Whether `ch[a..b]` is one space: two words written next to each other.
pub(crate) fn one_space(ch: &[char], a: usize, b: usize) -> bool {
    b == a + 1 && (ch[a] == ' ' || ch[a] == '\u{a0}')
}

/// Whether the word `ch[s..e]` is written with a capital and then lower case (a hyphen or apostrophe may start a
/// new capital: "Anne-Marie", "O'Neil").
pub(crate) fn title_case(ch: &[char], s: usize, e: usize) -> bool {
    if e < s + 2 || !ch[s].is_uppercase() {
        return false;
    }
    let mut lower = false;
    for k in s + 1..e {
        let c = ch[k];
        if c.is_lowercase() {
            lower = true;
        } else if c.is_uppercase() && !matches!(ch[k - 1], '-' | '\'' | '’') {
            return false;
        }
    }
    lower
}

/// The words a text writes in lower case: each run of letters between two characters that are not letters, as
/// written, when it holds no capital, outside e-mail addresses, handles and links (`haddad.charlotte@...` does not
/// write "charlotte" as a word). Built once per text, on the first lookup, so that asking whether the text uses a
/// name as a common word ("will", "grace") costs one lookup, and a text that never asks pays nothing.
#[derive(Debug, Default)]
pub(crate) struct LowerWords(OnceLock<FxSet<String>>);

impl LowerWords {
    /// The lower-case words of `ch`, collected on the first lookup: most texts never ask.
    fn collect(ch: &[char]) -> FxSet<String> {
        let mut set = FxSet::default();
        let mut i = 0;
        while i < ch.len() {
            if ch[i].is_whitespace() {
                i += 1;
                continue;
            }
            let chunk = i;
            while i < ch.len() && !ch[i].is_whitespace() {
                i += 1;
            }
            let c = &ch[chunk..i];
            if c.contains(&'@') || c.windows(3).any(|w| w == [':', '/', '/']) {
                continue;
            }
            let mut k = 0;
            while k < c.len() {
                if !c[k].is_alphabetic() {
                    k += 1;
                    continue;
                }
                let s = k;
                while k < c.len() && c[k].is_alphabetic() {
                    k += 1;
                }
                if !c[s..k].iter().any(|c| c.is_uppercase()) {
                    set.insert(c[s..k].iter().collect());
                }
            }
        }
        set
    }

    /// Whether the text `ch` (always the same text for one `LowerWords`) writes `word` (as written in a name) as a
    /// whole word in lower case.
    pub(crate) fn has(&self, ch: &[char], word: &str) -> bool {
        self.0.get_or_init(|| Self::collect(ch)).contains(&word.to_lowercase())
    }

    /// Whether the text `ch` writes `word`, already in lower case, as a whole word in lower case.
    pub(crate) fn has_folded(&self, ch: &[char], word: &str) -> bool {
        self.0.get_or_init(|| Self::collect(ch)).contains(word)
    }
}

/// The words of a text, split once per text: each word, and the words it writes in lower case.
#[derive(Debug, Default)]
pub(crate) struct TextWords {
    pub toks: Vec<Tok>,
    pub lower: LowerWords,
}

impl TextWords {
    /// The words of `ch`.
    pub(crate) fn of(ch: &[char]) -> TextWords {
        TextWords { toks: tokens(ch), lower: LowerWords::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folded_prefixes() {
        let ch: Vec<char> = "Grüße, Ana".chars().collect();
        let t: Vec<char> = fold_word("grüsse").chars().collect();
        assert_eq!(fold_prefix(&ch, 0, ch.len(), &t), Some(5));
    }

    #[test]
    fn words_fold_to_one_form() {
        assert_eq!(fold_word("Straße"), "strasse");
        assert_eq!(fold_word("Ærø-Bøje"), "aero-boje");
        assert_eq!(fold_word("D’Angelo"), "d'angelo");
    }

    #[test]
    fn lower_case_words() {
        let ch: Vec<char> =
            "Will you sign? It's your will, Grace-period. grace.hall@x.org https://x.org/hope".chars().collect();
        let l = LowerWords::default();
        assert!(l.has(&ch, "Will") && l.has(&ch, "period") && !l.has(&ch, "Grace") && !l.has(&ch, "sign?"));
        assert!(!l.has(&ch, "hall") && !l.has(&ch, "hope"), "addresses and links");
    }
}
