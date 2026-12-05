//! Whether a token looks like a handle someone chose, and the word lists of system, demo and team accounts.
use crate::matching::Rx;
use crate::rules;
use crate::text::chars::{all_digits, is_all_lower, is_alphabetic, is_decimal, is_digit, is_lower};
use std::collections::HashSet;
use std::sync::LazyLock;

/// System and filler accounts: admin, root, guest, noreply, none ...
pub(super) static GENERIC: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("contact.generic"));
/// Placeholder words: test, demo, foo, my, new, username ...
pub(super) static META: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("contact.meta"));
/// A team or company account: support, news, sales, hq, inc ...
pub(super) static ORG: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("contact.org"));
/// Top-level domains and file extensions: the last dotted part of a host or a file name.
static TLD: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("contact.tld"));
/// A version number ("v1.2.3", "2.0b").
static VERSION: LazyLock<Rx> = crate::rule!("contact.version");

/// How much a token looks like a handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// Not a handle.
    None,
    /// A plain lower-case word.
    Word,
    /// Clearly a handle: a digit, `.`, `_` or a leading `@`.
    Handle,
}

/// Whether every word of `words` is a system or placeholder word.
pub(super) fn all_generic(words: &[String]) -> bool {
    !words.is_empty() && words.iter().all(|w| GENERIC.contains(w) || META.contains(w))
}

/// Whether a word of `words` names a team or a company.
pub(super) fn any_org(words: &[String]) -> bool {
    words.iter().any(|w| ORG.contains(w))
}

/// The words of a lower-cased handle, split at the characters `split`.
pub(super) fn words_of(lowered: &str, split: impl Fn(char) -> bool) -> Vec<String> {
    lowered.split(split).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The shape of `h`.
pub(super) fn handle_shape(h: &str) -> Shape {
    let core = h.trim_start_matches('@');
    let chars: Vec<char> = core.chars().collect();
    let alpha = chars.iter().filter(|&&c| is_alphabetic(c)).count();
    if chars.len() < 2 || all_digits(core.chars()) || alpha == 0 {
        return Shape::None;
    }
    let lowered = core.to_lowercase();
    if GENERIC.contains(&lowered) {
        return Shape::None;
    }
    let words = words_of(&lowered, |c| matches!(c, '.' | '_' | '-') || is_decimal(c));
    if all_generic(&words) || any_org(&words) {
        return Shape::None; // test_user, admin2, data_team: a demo, system or team account
    }
    if core.contains('.') {
        let parts: Vec<&str> = core.split('.').collect();
        if parts.last().is_some_and(|p| TLD.contains(&p.to_lowercase())) || parts.iter().any(|p| p.is_empty()) {
            return Shape::None; // a domain or a file name
        }
    }
    if VERSION.is_full_match(&lowered) {
        return Shape::None;
    }
    if h.starts_with('@') {
        return Shape::Handle;
    }
    let digits = chars.iter().filter(|&&c| is_digit(c)).count();
    let hex = chars.len() >= 12 && chars.iter().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    if digits > 6 || digits > alpha || hex {
        return Shape::None; // a hash, a hex ID or a number-heavy code
    }
    if !chars.iter().any(|&c| is_lower(c)) || alpha < 3 {
        return Shape::None; // an ID or code (ACC-1234), a number with a unit (15s, 3rd)
    }
    if digits > 0 || core.contains(['_', '.']) {
        return Shape::Handle;
    }
    if is_all_lower(core.chars()) && chars.len() >= 3 {
        return Shape::Word;
    }
    Shape::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_words_and_non_handles() {
        for h in ["@ana", "marta_k92", "j.novak", "petrav41"] {
            assert_eq!(handle_shape(h), Shape::Handle, "{h}");
        }
        assert_eq!(handle_shape("ilsevogel"), Shape::Word);
        assert_eq!(handle_shape("olli-pekka"), Shape::Word);
        for h in [
            "admin",
            "test_user",
            "acme_support",
            "report.pdf",
            "anna.example.com",
            "v1.2.3",
            "ACC-1234",
            "15s",
            "3fa94c2e9b1d",
            "30571946",
            "Anna",
            "a..b",
        ] {
            assert_eq!(handle_shape(h), Shape::None, "{h}");
        }
    }

    #[test]
    fn account_words() {
        assert!(all_generic(&words_of("test_user", |c| c == '_')));
        assert!(!all_generic(&[]));
        assert!(any_org(&words_of("acme_support", |c| c == '_')));
    }
}
