//! The folded form of a text: lower case and accents removed, always the same length as the text, so offsets
//! are shared.
use crate::text::chars::lower_single;
use std::collections::HashMap;
use std::sync::LazyLock;

static FOLD: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    let pairs: Vec<char> = crate::rules::words::<String>("cues.fold_pairs").chars().collect();
    let mut m = HashMap::new();
    let mut i = 0;
    while i + 1 < pairs.len() {
        m.insert(pairs[i], pairs[i + 1]);
        i += 3;
    }
    m
});

/// `fold_char` for every code point below `LOW` (Latin, Greek, Cyrillic, Hebrew, Arabic...), computed once from the
/// definition: the per-character hash lookup and case mapping were a measurable share of building the cues.
const LOW: usize = 0x800;
/// A fixed-size array, so an index already checked against `LOW` needs no bounds check.
static LOW_TABLE: LazyLock<Box<[char; LOW]>> = LazyLock::new(|| {
    let v: Vec<char> = (0u32..).take(LOW).map(|u| char::from_u32(u).map_or('\0', fold_char_slow)).collect();
    v.into_boxed_slice().try_into().expect("LOW entries")
});

fn fold_char_slow(c: char) -> char {
    // a dotted capital I folds to a plain i; a character whose lower case is longer than one character stays as it is
    let l = if c == '\u{130}' { 'i' } else { lower_single(c).unwrap_or(c) };
    *FOLD.get(&l).unwrap_or(&l)
}

#[inline]
#[must_use]
pub fn fold_char(c: char) -> char {
    if (c as usize) < LOW {
        LOW_TABLE[c as usize]
    } else {
        fold_char_slow(c)
    }
}

#[must_use]
pub fn fold(text: &str) -> String {
    // fold_char inlined, with the table reference taken once instead of a LazyLock check per character
    let low: &[char; LOW] = &LOW_TABLE;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        out.push(if (c as usize) < LOW { low[c as usize] } else { fold_char_slow(c) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_lowers_and_strips_accents() {
        assert_eq!(fold("Num\u{e9}ro de S\u{c9}CURIT\u{c9}"), "numero de securite");
        assert_eq!(fold("\u{130}D"), "id", "dotted capital I folds to a plain i");
    }

    #[test]
    fn fold_keeps_the_length_in_code_points() {
        for s in
            ["Stra\u{df}e", "\u{130}stanbul", "\u{1f600} \u{41f}\u{410}\u{421}\u{41f}\u{41e}\u{420}\u{422}", "\u{fb01}"]
        {
            assert_eq!(fold(s).chars().count(), s.chars().count(), "{s}");
        }
    }

    #[test]
    fn fold_char_agrees_with_fold() {
        let s = "\u{c0}\u{c9}\u{ce}\u{d5}\u{dc} \u{391}\u{3a9} \u{410}\u{42f} \u{5d0} \u{1e9e} \u{ff21}";
        let one: String = s.chars().map(fold_char).collect();
        assert_eq!(one, fold(s));
    }
}
