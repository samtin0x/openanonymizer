//! String helpers: whitespace splitting and trimming a set of characters off the ends of a string.

/// The words of `s`: split on runs of whitespace ([`is_space`](crate::text::chars::is_space)), no empty strings.
pub(crate) fn split_ws(s: &str) -> Vec<&str> {
    s.split(crate::text::chars::is_space).filter(|w| !w.is_empty()).collect()
}

/// `s` without the trailing characters that occur in `chars`.
#[must_use]
pub(crate) fn trim_end_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_end_matches(|c| chars.contains(c))
}

/// `s` without the leading characters that occur in `chars`.
#[must_use]
pub(crate) fn trim_start_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_start_matches(|c| chars.contains(c))
}

/// `s` without the leading and trailing characters that occur in `chars`.
#[must_use]
pub(crate) fn trim_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_matches(|c| chars.contains(c))
}

/// `s` without leading and trailing whitespace ([`is_space`](crate::text::chars::is_space)).
pub(crate) fn trim_ws(s: &str) -> &str {
    s.trim_matches(crate::text::chars::is_space)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_helpers_trim_the_given_characters() {
        assert_eq!(trim_end_chars("12.,", ".,"), "12");
        assert_eq!(trim_start_chars("\"\u{ab}Name", "\"\u{ab}"), "Name");
        assert_eq!(trim_chars(".a.b.", "."), "a.b");
        assert_eq!(trim_ws("\u{a0} x y\n"), "x y");
        assert_eq!(trim_end_chars("...", "."), "");
    }

    #[test]
    fn split_ws_drops_empty_words() {
        assert_eq!(split_ws("  a\tb\u{a0}c\u{3000}d\n "), ["a", "b", "c", "d"]);
        assert!(split_ws(" \t ").is_empty());
    }
}
