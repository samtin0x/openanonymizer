//! The character classes the rules count digits, letters, spaces and case with (Unicode 15.0). The letter, digit,
//! decimal and space tables are the checksum crate's (`cargo xtask gen-stdnum-tables`), the others are generated
//! by `cargo xtask gen-unicode`; ASCII is answered without a table.
//!
//! They differ from the `char` methods of the standard library on purpose: a digit includes superscripts and
//! circled digits ([`is_digit`]) besides the decimal digits of every script ([`is_decimal`]), and the field and
//! record separators `\x1c`..`\x1f` are spaces ([`is_space`]).

use super::char_tables as tables;
use openanonymizer_stdnum::unicode;
use std::borrow::Borrow;

#[inline]
pub(crate) fn in_ranges(t: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    t.binary_search_by(|&(a, b)| {
        if b < c {
            std::cmp::Ordering::Less
        } else if a > c {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

/// A letter or a digit of any kind ([`is_alphabetic`], [`is_digit`], and the other numeric characters).
#[inline]
#[must_use]
pub fn is_alphanumeric(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    in_ranges(tables::ALPHANUMERIC, c)
}

/// A letter (Unicode categories Lu, Ll, Lt, Lm and Lo).
#[inline]
#[must_use]
pub fn is_alphabetic(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    unicode::is_alphabetic(c)
}

/// A digit: a decimal digit of any script, or another digit (superscripts, circled digits...).
#[inline]
#[must_use]
pub fn is_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    unicode::is_digit(c)
}

/// A decimal digit of any script (Unicode category Nd).
#[inline]
#[must_use]
pub fn is_decimal(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    unicode::is_decimal(c)
}

/// White space, including the separators `\x1c`..`\x1f`.
#[inline]
#[must_use]
pub fn is_space(c: char) -> bool {
    if c.is_ascii() {
        return matches!(c, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\x1c'..='\x1f' | ' ');
    }
    unicode::is_space(c)
}

/// An upper-case letter.
#[inline]
#[must_use]
pub fn is_upper(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_uppercase();
    }
    in_ranges(tables::UPPER, c)
}

/// A lower-case letter.
#[inline]
#[must_use]
pub fn is_lower(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_lowercase();
    }
    in_ranges(tables::LOWER, c)
}

/// A title-case letter (Unicode category Lt, such as `ǅ`).
#[inline]
#[must_use]
pub fn is_title(c: char) -> bool {
    if c.is_ascii() {
        return false;
    }
    in_ranges(tables::TITLE, c)
}

/// There is at least one character, and every one satisfies `pred`.
fn all_nonempty<C: Borrow<char>>(chars: impl IntoIterator<Item = C>, pred: impl Fn(char) -> bool) -> bool {
    let mut any = false;
    for c in chars {
        if !pred(*c.borrow()) {
            return false;
        }
        any = true;
    }
    any
}

/// At least one character, and every one a digit ([`is_digit`]); takes a char slice or a `str::chars()`.
#[must_use]
pub fn all_digits<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> bool {
    all_nonempty(chars, is_digit)
}

/// At least one character, and every one a letter ([`is_alphabetic`]).
#[must_use]
pub fn all_alphabetic<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> bool {
    all_nonempty(chars, is_alphabetic)
}

/// At least one character, and every one a letter or a digit ([`is_alphanumeric`]).
#[must_use]
pub fn all_alphanumeric<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> bool {
    all_nonempty(chars, is_alphanumeric)
}

/// Every cased character is upper case, and there is at least one.
#[must_use]
pub fn is_all_upper<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> bool {
    let mut cased = false;
    for c in chars {
        let c = *c.borrow();
        if is_lower(c) || is_title(c) {
            return false;
        }
        cased |= is_upper(c);
    }
    cased
}

/// Every cased character is lower case, and there is at least one.
#[must_use]
pub fn is_all_lower<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> bool {
    let mut cased = false;
    for c in chars {
        let c = *c.borrow();
        if is_upper(c) || is_title(c) {
            return false;
        }
        cased |= is_lower(c);
    }
    cased
}

/// A character with case: its lower and upper case differ (a letter of a cased script).
#[must_use]
pub fn char_has_case(c: char) -> bool {
    c.to_lowercase().ne(c.to_uppercase())
}

/// The text has a character with case.
pub fn has_case(s: &str) -> bool {
    s.chars().any(char_has_case)
}

/// How many of `chars` are digits ([`is_digit`]); takes a char slice or a `str::chars()` iterator.
pub fn count_digits<C: Borrow<char>>(chars: impl IntoIterator<Item = C>) -> usize {
    chars.into_iter().filter(|c| is_digit(*c.borrow())).count()
}

/// The first character of `s` satisfies `pred` (false for an empty `s`).
pub fn first_is(s: &str, pred: impl Fn(char) -> bool) -> bool {
    s.chars().next().is_some_and(pred)
}

/// Lower case of one character when it maps to exactly one character (else None).
#[inline]
#[must_use]
pub fn lower_single(c: char) -> Option<char> {
    if c.is_ascii() {
        return Some(c.to_ascii_lowercase());
    }
    let mut it = c.to_lowercase();
    let a = it.next()?;
    if it.next().is_some() {
        None
    } else {
        Some(a)
    }
}

/// The value of a string of decimal digits of any script (`None` if a character is not a decimal digit, the
/// string is empty or the value exceeds `i64`).
#[must_use]
pub fn parse_decimal(s: &str) -> Option<i64> {
    let mut v: i64 = 0;
    let mut any = false;
    for c in s.chars() {
        let d = i64::from(c.to_digit(10).or_else(|| unicode::decimal_value(c))?);
        v = v.checked_mul(10)?.checked_add(d)?;
        any = true;
    }
    if any {
        Some(v)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_letters_spaces_and_case_beyond_ascii() {
        // '²' is a digit but not a decimal digit; '٣' is both
        assert!(is_digit('\u{b2}') && !is_decimal('\u{b2}'));
        assert!(is_digit('\u{663}') && is_decimal('\u{663}'));
        assert!(is_alphabetic('\u{e9}') && is_alphanumeric('\u{e9}') && !is_alphabetic('1'));
        assert!(is_space('\u{1c}') && is_space('\u{a0}') && !is_space('\u{200b}'));
        assert!(is_upper('\u{c9}') && is_lower('\u{e9}') && is_title('\u{1c5}'));
    }

    #[test]
    fn text_predicates_need_at_least_one_character() {
        assert!(all_digits("12".chars()) && !all_digits("".chars()) && !all_digits(['1', 'a']));
        assert!(is_all_upper("AB-1".chars()) && !is_all_upper("1-2".chars()) && !is_all_upper("Ab".chars()));
        assert!(is_all_lower("ab-1".chars()) && !is_all_lower("\u{1c5}a".chars()));
    }

    #[test]
    fn parse_decimal_reads_unicode_decimal_digits() {
        assert_eq!(parse_decimal("0042"), Some(42));
        assert_eq!(parse_decimal("\u{663}\u{664}"), Some(34));
        assert_eq!(parse_decimal(""), None);
        assert_eq!(parse_decimal("4a"), None);
        assert_eq!(parse_decimal("\u{b2}"), None, "a superscript is a digit but not decimal");
        // beyond i64: None (no identifier is that long)
        assert_eq!(parse_decimal("99999999999999999999"), None);
    }

    #[test]
    fn lower_single_only_for_single_character_mappings() {
        assert_eq!(lower_single('A'), Some('a'));
        assert_eq!(lower_single('\u{c9}'), Some('\u{e9}'));
        assert_eq!(lower_single('\u{130}'), None, "U+0130 lowers to two code points");
    }
}
