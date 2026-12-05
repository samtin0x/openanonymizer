//! Sets of code points, read from Rust regex classes: the character tests that run in code instead of in a regex
//! (class runs, start candidates, digit runs, one-character lookbehinds).

use crate::text::chars::in_ranges;
use regex_syntax::hir::{Class, Hir, HirKind};
use std::sync::LazyLock;

/// A set of code points: an ASCII bitmap plus sorted, disjoint ranges.
#[derive(Clone, Debug)]
pub(crate) struct CharSet {
    ascii: [bool; 128],
    ranges: Vec<(u32, u32)>,
}

impl CharSet {
    /// Whether `c` is in the set.
    #[inline]
    pub(crate) fn has(&self, c: char) -> bool {
        let u = c as u32;
        if u < 128 {
            return self.ascii[u as usize];
        }
        in_ranges(&self.ranges, c)
    }

    fn from_ranges(ranges: Vec<(u32, u32)>) -> CharSet {
        let mut ascii = [false; 128];
        for &(a, b) in &ranges {
            for u in a..=b.min(127) {
                ascii[u as usize] = true;
            }
        }
        CharSet { ascii, ranges }
    }

    /// The set of one Rust regex class (or single character) such as `[A-Za-z0-9]` or `\d`, case-folded when
    /// `ignore_case` is set. None when `class` is not a one-character matcher.
    pub(crate) fn parse(class: &str, ignore_case: bool) -> Option<CharSet> {
        let pattern = if ignore_case { format!("(?i){class}") } else { class.to_owned() };
        let hir = regex_syntax::ParserBuilder::new().utf8(true).unicode(true).build().parse(&pattern).ok()?;
        CharSet::of_hir(&hir)
    }

    /// The set of a one-character HIR node: a Unicode class or a literal of exactly one code point.
    pub(crate) fn of_hir(hir: &Hir) -> Option<CharSet> {
        let ranges = match hir.kind() {
            HirKind::Class(Class::Unicode(c)) => {
                c.ranges().iter().map(|r| (r.start() as u32, r.end() as u32)).collect()
            }
            HirKind::Literal(l) => {
                let mut it = std::str::from_utf8(&l.0).ok()?.chars();
                let c = it.next()?;
                if it.next().is_some() {
                    return None;
                }
                vec![(c as u32, c as u32)]
            }
            _ => return None,
        };
        Some(CharSet::from_ranges(ranges))
    }

    /// Whether the set has no code point.
    pub(crate) fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Every code point of `self` is in `o`.
    pub(crate) fn subset_of(&self, o: &CharSet) -> bool {
        let mut j = 0;
        for &(a, b) in &self.ranges {
            while j < o.ranges.len() && o.ranges[j].1 < a {
                j += 1;
            }
            match o.ranges.get(j) {
                Some(&(c, d)) if c <= a && b <= d => {}
                _ => return false,
            }
        }
        true
    }
}

/// `\d` (Unicode Nd), as the regex engine sees it.
pub(crate) static DIGIT: LazyLock<CharSet> = LazyLock::new(|| CharSet::parse(r"\d", false).expect(r"\d class"));

/// Whether `c` matches `\d` in the regex engine (the class of the digit-run gate and `Text::digit_run`).
#[inline]
pub(crate) fn is_regex_digit(c: char) -> bool {
    DIGIT.has(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_classes_and_single_characters() {
        let alnum = CharSet::parse("[A-Za-z0-9]", false).unwrap();
        assert!(alnum.has('a') && alnum.has('Z') && alnum.has('7') && !alnum.has('-') && !alnum.has('\u{e9}'));
        let e = CharSet::parse("\u{e9}", true).unwrap();
        assert!(e.has('\u{e9}') && e.has('\u{c9}') && !e.has('e'));
        assert!(CharSet::parse("ab", false).is_none(), "two characters are not a class");
        assert!(CharSet::parse(r"\b", false).is_none());
    }

    #[test]
    fn digits_are_unicode_nd() {
        assert!(is_regex_digit('7') && is_regex_digit('\u{663}') && !is_regex_digit('x'));
        assert!(CharSet::parse("[0-9]", false).unwrap().subset_of(&DIGIT));
        assert!(!CharSet::parse("[0-9a]", false).unwrap().subset_of(&DIGIT));
    }
}
