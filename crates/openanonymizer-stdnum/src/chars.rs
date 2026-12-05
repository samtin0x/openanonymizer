// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported to Rust from python-stdnum 2.2 (Copyright (C) 2010-2026 Arthur de Jong and others); modified 2026.
// See NOTICE and COPYING.LESSER in this crate.
//! The text model of the validators: a number is a sequence of code points (`Vec<char>` / `&[char]`), read with
//! the character classes of Unicode 15.0 (`tables`), and every way it can fail is an [`Invalid`].

use crate::tables;

/// Why a number is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Invalid {
    /// A component is out of range: a date, a region or a register code (python-stdnum's `InvalidComponent`, the
    /// one reason a validator may catch from another, as `be.ssn` does).
    Component,
    /// The format, the length or a check digit is wrong.
    Number,
    /// The text cannot be read the way the validator reads it: a character that is not a digit where a number is
    /// parsed, or a position past the end.
    Malformed,
}

/// The result of a validation step.
pub(crate) type Result<T, E = Invalid> = std::result::Result<T, E>;

/// `Ok` when `cond` holds, else [`Invalid::Number`].
#[inline]
pub(crate) fn ensure(cond: bool) -> Result<()> {
    if cond {
        Ok(())
    } else {
        Err(Invalid::Number)
    }
}

/// `Ok` when `cond` holds, else [`Invalid::Component`].
#[inline]
pub(crate) fn ensure_component(cond: bool) -> Result<()> {
    if cond {
        Ok(())
    } else {
        Err(Invalid::Component)
    }
}

fn in_ranges(t: &[(u32, u32)], c: char) -> bool {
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

/// White space: the separators and the control characters that separate fields and lines (`\x1c`..`\x1f`
/// included).
#[must_use]
pub fn is_space(c: char) -> bool {
    in_ranges(tables::SPACE, c)
}

/// A digit: the decimal digits of every script, and the other digits (superscripts, circled digits...).
#[must_use]
pub fn is_digit(c: char) -> bool {
    in_ranges(tables::DIGIT, c)
}

/// A decimal digit of any script (Unicode category Nd).
#[must_use]
pub fn is_decimal(c: char) -> bool {
    in_ranges(tables::DECIMAL, c)
}

/// A letter (Unicode categories Lu, Ll, Lt, Lm and Lo).
#[must_use]
pub fn is_alphabetic(c: char) -> bool {
    in_ranges(tables::ALPHABETIC, c)
}

/// The value of a decimal digit of any script.
#[must_use]
pub fn decimal_value(c: char) -> Option<u32> {
    if c.is_ascii_digit() {
        return Some(u32::from(c) - u32::from('0'));
    }
    if !is_decimal(c) {
        return None;
    }
    // Unicode decimal digits come in contiguous runs 0..9; find the run's zero.
    let code = u32::from(c);
    let runs = tables::DECIMAL;
    let (zero, _) = runs[runs.partition_point(|&(_, last)| last < code)];
    Some((code - zero) % 10)
}

/// Non-empty, and every character a digit ([`is_digit`]).
pub(crate) fn all_digits(v: &[char]) -> bool {
    !v.is_empty() && v.iter().all(|&c| is_digit(c))
}

/// Non-empty, and every character a letter ([`is_alphabetic`]).
pub(crate) fn all_alphabetic(v: &[char]) -> bool {
    !v.is_empty() && v.iter().all(|&c| is_alphabetic(c))
}

/// Non-empty ASCII digits; one final newline is accepted after them (the `^[0-9]+$` test of python-stdnum's
/// `isdigits`).
pub(crate) fn is_digits(v: &[char]) -> bool {
    let body = v.strip_suffix(&['\n']).unwrap_or(v);
    !body.is_empty() && body.iter().all(char::is_ascii_digit)
}

/// Whether a pattern that consumed the first `n` characters of `v` reached its end: the end of `v`, or one final
/// newline (the `$` of python-stdnum's patterns).
pub(crate) fn ends_at(v: &[char], n: usize) -> bool {
    v.len() == n || (v.len() == n + 1 && v[n] == '\n')
}

pub(crate) fn to_chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// Sub-sequences and single characters of a number. A range past the end is cut at the end, so a short number
/// gives a shorter (or empty) part, never a panic.
pub(crate) trait CharSlice {
    /// The first `n` characters.
    fn head(&self, n: usize) -> &[char];
    /// The last `n` characters.
    fn tail(&self, n: usize) -> &[char];
    /// The characters from index `start` on.
    fn after(&self, start: usize) -> &[char];
    /// All but the last `n` characters.
    fn drop_last(&self, n: usize) -> &[char];
    /// The characters `start..end`.
    fn span(&self, start: usize, end: usize) -> &[char];
    /// The character at `i`, or [`Invalid::Malformed`] past the end.
    fn char_at(&self, i: usize) -> Result<char>;
    /// The character `i` places before the last one (0: the last), or [`Invalid::Malformed`].
    fn nth_last(&self, i: usize) -> Result<char>;
    /// The last character, or [`Invalid::Malformed`] when there is none.
    fn last_char(&self) -> Result<char> {
        self.nth_last(0)
    }
    /// The characters equal those of `s`.
    fn is(&self, s: &str) -> bool;
    /// The characters start with those of `prefix`.
    fn starts_with_str(&self, prefix: &str) -> bool;
    /// The characters as a `String`.
    fn text(&self) -> String;
    /// The integer the characters spell ([`parse_integer`]), as an `i64`.
    fn parse_i64(&self) -> Result<i64>;
}

impl CharSlice for [char] {
    fn head(&self, n: usize) -> &[char] {
        &self[..n.min(self.len())]
    }

    fn tail(&self, n: usize) -> &[char] {
        &self[self.len().saturating_sub(n)..]
    }

    fn after(&self, start: usize) -> &[char] {
        &self[start.min(self.len())..]
    }

    fn drop_last(&self, n: usize) -> &[char] {
        &self[..self.len().saturating_sub(n)]
    }

    fn span(&self, start: usize, end: usize) -> &[char] {
        self.head(end).after(start)
    }

    fn char_at(&self, i: usize) -> Result<char> {
        self.get(i).copied().ok_or(Invalid::Malformed)
    }

    fn nth_last(&self, i: usize) -> Result<char> {
        self.iter().rev().nth(i).copied().ok_or(Invalid::Malformed)
    }

    fn is(&self, s: &str) -> bool {
        self.iter().copied().eq(s.chars())
    }

    fn starts_with_str(&self, prefix: &str) -> bool {
        let mut it = self.iter();
        prefix.chars().all(|p| it.next() == Some(&p))
    }

    fn text(&self) -> String {
        self.iter().collect()
    }

    fn parse_i64(&self) -> Result<i64> {
        i64::try_from(parse_integer(self)?).map_err(|_| Invalid::Malformed)
    }
}

/// The position of `c` in `alphabet`, or [`Invalid::Malformed`] when it is not there.
pub(crate) fn index_in(alphabet: &str, c: char) -> Result<i64> {
    alphabet.chars().position(|x| x == c).and_then(|p| i64::try_from(p).ok()).ok_or(Invalid::Malformed)
}

/// `v` without white space ([`is_space`]) at either end.
pub(crate) fn trim(v: &[char]) -> Vec<char> {
    let start = v.iter().position(|&c| !is_space(c)).unwrap_or(v.len());
    let end = v.iter().rposition(|&c| !is_space(c)).map_or(start, |i| i + 1);
    v[start..end].to_vec()
}

/// `v` without the leading copies of `c`.
pub(crate) fn trim_start_char(v: &[char], c: char) -> Vec<char> {
    let start = v.iter().position(|&x| x != c).unwrap_or(v.len());
    v[start..].to_vec()
}

/// Upper case with the full case mapping (one character may become several).
pub(crate) fn to_upper(v: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(v.len());
    for &c in v {
        if c.is_ascii() {
            out.push(c.to_ascii_uppercase());
        } else {
            out.extend(c.to_uppercase());
        }
    }
    out
}

/// `v` left-padded with zeros to `width` characters; the zeros go after a leading sign.
pub(crate) fn pad_zeros(v: &[char], width: usize) -> Vec<char> {
    let Some(pad) = width.checked_sub(v.len()).filter(|&p| p > 0) else {
        return v.to_vec();
    };
    let (sign, digits) = match v.split_first() {
        Some((&c, rest)) if c == '+' || c == '-' => (Some(c), rest),
        _ => (None, v),
    };
    sign.into_iter().chain(std::iter::repeat_n('0', pad)).chain(digits.iter().copied()).collect()
}

/// python-stdnum's `util.clean(number, deletechars)`: Unicode punctuation, spaces and digit variants become their
/// ASCII form, then the characters of `delete` are removed.
pub(crate) fn clean(v: &[char], delete: &str) -> Vec<char> {
    v.iter()
        .map(|&c| match tables::CHAR_MAP.binary_search_by(|&(a, _)| a.cmp(&c)) {
            Ok(i) => tables::CHAR_MAP[i].1,
            Err(_) => c,
        })
        .filter(|c| !delete.contains(*c))
        .collect()
}

/// The value of one decimal digit of any script, or [`Invalid::Malformed`].
pub(crate) fn digit_value(c: char) -> Result<i64> {
    decimal_value(c).map(i64::from).ok_or(Invalid::Malformed)
}

/// A base-10 integer: optional white space around it, an optional sign, then decimal digits of any script with
/// single underscores between them.
pub(crate) fn parse_integer(v: &[char]) -> Result<i128> {
    parse_integer_radix(v, 10)
}

/// An integer in `radix` (at most 36): as [`parse_integer`], with ASCII letters for the digits above 9.
pub(crate) fn parse_integer_radix(v: &[char], radix: u32) -> Result<i128> {
    let s = trim(v);
    let (negative, body) = match s.split_first() {
        Some((&c, rest)) if c == '+' || c == '-' => (c == '-', rest),
        _ => (false, &s[..]),
    };
    if body.is_empty() || body.first() == Some(&'_') || body.last() == Some(&'_') {
        return Err(Invalid::Malformed);
    }
    let mut value: i128 = 0;
    let mut after_underscore = false;
    for &c in body {
        if c == '_' {
            if after_underscore {
                return Err(Invalid::Malformed);
            }
            after_underscore = true;
            continue;
        }
        after_underscore = false;
        let d = digit_in_radix(c, radix).ok_or(Invalid::Malformed)?;
        value = value
            .checked_mul(i128::from(radix))
            .and_then(|x| x.checked_add(i128::from(d)))
            .ok_or(Invalid::Malformed)?;
    }
    Ok(if negative { -value } else { value })
}

/// The value of one digit in `radix`: a decimal digit of any script, or an ASCII letter.
pub(crate) fn digit_in_radix(c: char, radix: u32) -> Option<u32> {
    let d = if let Some(d) = decimal_value(c) {
        d
    } else if c.is_ascii_alphabetic() {
        u32::from(c.to_ascii_lowercase()) - u32::from('a') + 10
    } else {
        return None;
    };
    (d < radix).then_some(d)
}

/// The sum of each weight times the digit beside it (as many terms as the shorter of the two has).
pub(crate) fn weighted_sum(weights: &[i64], v: &[char]) -> Result<i64> {
    weights.iter().zip(v).try_fold(0, |sum, (w, &c)| Ok(sum + w * digit_value(c)?))
}

/// The character at `index` of `alphabet`, for an index a validator reduced modulo the alphabet's length.
///
/// # Panics
/// If `index` is negative or not below the alphabet's length, which that reduction rules out.
pub(crate) fn alphabet_char<I: TryInto<usize>>(alphabet: &str, index: I) -> char {
    index
        .try_into()
        .ok()
        .and_then(|i| alphabet.chars().nth(i))
        .expect("a check index is reduced modulo the length of its alphabet")
}

/// `c` is the one decimal digit of `x` (false for a negative `x` or one above 9).
pub(crate) fn is_digit_of(c: char, x: i64) -> bool {
    u32::try_from(x).ok().and_then(|x| char::from_digit(x, 10)) == Some(c)
}

pub(crate) fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub(crate) fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// A date of years 1 to 9999.
pub(crate) fn is_calendar_date(y: i64, m: i64, d: i64) -> bool {
    (1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

/// The date, or [`Invalid::Component`] when it is not one ([`is_calendar_date`]).
pub(crate) fn calendar_date(y: i64, m: i64, d: i64) -> Result<crate::Date> {
    if !is_calendar_date(y, m, d) {
        return Err(Invalid::Component);
    }
    let field = |x: i64| u32::try_from(x).map_err(|_| Invalid::Component);
    Ok((i32::try_from(y).map_err(|_| Invalid::Component)?, field(m)?, field(d)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_past_the_end_are_cut() {
        let v = to_chars("abc");
        assert_eq!(v.head(5), ['a', 'b', 'c']);
        assert_eq!(v.tail(2), ['b', 'c']);
        assert!(v.after(4).is_empty());
        assert!(v.drop_last(5).is_empty());
        assert_eq!(v.span(1, 9), ['b', 'c']);
        assert!(v.span(2, 1).is_empty());
        assert_eq!((v.nth_last(2), v.nth_last(3)), (Ok('a'), Err(Invalid::Malformed)));
    }

    #[test]
    fn integers_take_space_signs_underscores_and_any_script() {
        let int = |s: &str| parse_integer(&to_chars(s));
        assert_eq!(int(" -1_000 "), Ok(-1000));
        assert_eq!(int("\u{663}\u{664}"), Ok(34));
        for bad in ["", "+", "_1", "1_", "1__0", "1a", "\u{b2}"] {
            assert_eq!(int(bad), Err(Invalid::Malformed), "{bad:?}");
        }
        assert_eq!(parse_integer_radix(&to_chars("z"), 36), Ok(35));
    }

    #[test]
    fn zero_padding_keeps_a_leading_sign() {
        assert_eq!(pad_zeros(&to_chars("-42"), 5), to_chars("-0042"));
        assert_eq!(pad_zeros(&to_chars("123"), 2), to_chars("123"));
    }

    #[test]
    fn digit_strings_accept_one_final_newline() {
        assert!(is_digits(&to_chars("123\n")));
        assert!(!is_digits(&to_chars("123\n\n")) && !is_digits(&to_chars("\n")));
    }
}
