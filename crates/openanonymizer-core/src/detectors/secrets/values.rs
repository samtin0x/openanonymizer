//! Value checks: entropy, placeholders and documentation examples, and the shape of a password.

use crate::detectors::secrets::LazyRx;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use crate::{rule, rx};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static FILEISH: LazyRx = rule!("secrets.fileish");
static DEMO_PW: LazyRx = rule!("secrets.demo_pw");
static PLACEHOLDER: LazyRx = rule!("secrets.placeholder");
static DOC_EXAMPLES: LazyLock<Vec<String>> = LazyLock::new(|| rules::words("secrets.doc_examples"));

// small shape tests of a candidate value
static WORD_CAP: LazyRx = rx!(r"[A-Za-z][a-z]+");
static WORD_LOW: LazyRx = rx!(r"[a-z]+");
static D13: LazyRx = rx!(r"\d{1,3}");
static LOWER: LazyRx = rx!(r"[a-z]");
static UPPER: LazyRx = rx!(r"[A-Z]");
static DIGIT: LazyRx = rx!(r"\d");
static OTHER: LazyRx = rx!(r"[^A-Za-z0-9]");
static NUMERIC: LazyRx = rx!(r"[\p{Nd}.\-/:]+");
static WORDS: LazyRx = rx!(r"[A-Za-z]+(?:[_\-][A-Za-z]+)*");
static ENVVAR: LazyRx = rx!(r"[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+");
static DOTTED: LazyRx = rx!(r"[A-Za-z_$][\p{L}\p{N}_$]*(?:\.[A-Za-z_$][\p{L}\p{N}_$]*)+");
static TEMPLATE: LazyRx = rx!(r"[A-Z_]+");

/// Shannon entropy in bits per character, -sum(c / n * log2(c / n)), with compensated (Neumaier) summation so
/// the result does not depend on the order of the terms beyond the last bits. The terms are summed in
/// first-occurrence order.
#[allow(clippy::cast_precision_loss, reason = "character counts are far below 2^52, where f64 stays exact")]
pub(crate) fn shannon(value: &str) -> f64 {
    let ch: Vec<char> = value.chars().collect();
    if ch.is_empty() {
        return 0.0;
    }
    let n = ch.len() as f64;
    let mut order: Vec<char> = vec![];
    let mut counts: HashMap<char, usize> = HashMap::new();
    for &c in &ch {
        let e = counts.entry(c).or_insert(0);
        if *e == 0 {
            order.push(c);
        }
        *e += 1;
    }
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for c in order {
        let p = counts[&c] as f64 / n;
        let x = p * p.log2();
        let t = sum + x;
        if sum.abs() >= x.abs() {
            comp += (sum - t) + x;
        } else {
            comp += (x - t) + sum;
        }
        sum = t;
    }
    -(sum + comp)
}

/// `(.)\1{5,}`: one character (not a newline) repeated six or more times.
fn has_run6(s: &str) -> bool {
    let mut prev: Option<char> = None;
    let mut run = 0;
    for c in s.chars() {
        if Some(c) == prev && c != '\n' {
            run += 1;
            if run >= 6 {
                return true;
            }
        } else {
            prev = Some(c);
            run = 1;
        }
    }
    false
}

pub(crate) fn placeholder(v: &str, body: Option<&str>, rep_ok: bool) -> bool {
    if DOC_EXAMPLES.iter().any(|e| v.contains(e.as_str())) {
        return true;
    }
    if PLACEHOLDER.is_match(&Text::new(v)) {
        return true;
    }
    let b = body.unwrap_or(v);
    if !rep_ok && has_run6(b) {
        return true;
    }
    let bl = b.chars().count();
    let distinct = b.chars().collect::<HashSet<char>>().len();
    bl >= 12 && distinct < 5usize.max((bl / 6).min(12))
}

pub(crate) fn entropy_ok(v: &str) -> bool {
    let ch: Vec<char> = v.chars().collect();
    if ch.len() < 16 || placeholder(v, None, false) {
        return false;
    }
    if chars::all_digits(&ch) || NUMERIC.is_full_match(v) {
        return false;
    }
    if v.contains("://") || v.starts_with('/') || FILEISH.is_match(&Text::new(v)) {
        return false;
    }
    if v.contains('.') && v.split('.').filter(|s| !s.is_empty()).all(|s| chars::all_alphabetic(s.chars())) {
        return false; // a domain / dotted name
    }
    if WORDS.is_full_match(v) || ENVVAR.is_full_match(v) {
        return false;
    }
    if DOTTED.is_full_match(v) && v.split('.').all(|seg| seg.chars().filter(|&c| chars::is_digit(c)).count() <= 2) {
        return false;
    }
    let has_d = ch.iter().any(|&c| chars::is_digit(c));
    let has_a = ch.iter().any(|&c| chars::is_alphabetic(c));
    let e = shannon(v);
    if has_d && has_a {
        return e >= if ch.len() < 24 { 3.0 } else { 3.3 };
    }
    ch.len() >= 24 && e >= 4.0 && ch.iter().any(|&c| chars::is_upper(c)) && ch.iter().any(|&c| chars::is_lower(c))
}

pub(crate) fn pw_ok(v: &str) -> bool {
    let low = v.to_lowercase();
    if placeholder(v, None, false)
        || matches!(
            low.as_str(),
            "password"
                | "passwort"
                | "secret"
                | "none"
                | "null"
                | "true"
                | "false"
                | "required"
                | "optional"
                | "hidden"
        )
    {
        return false;
    }
    let t = Text::new(v);
    if DEMO_PW.find_anchored(&t, 0, t.len()).is_some() {
        return false;
    }
    if WORD_CAP.is_full_match(v) || WORD_LOW.is_full_match(v) {
        return false;
    }
    if D13.is_full_match(v) {
        return false;
    }
    let classes = [&*LOWER, &*UPPER, &*DIGIT, &*OTHER].iter().filter(|r| r.is_match(&t)).count();
    classes >= 2 && t.len() >= 6
}

pub(crate) fn pw_value_ok(v: &str) -> bool {
    if v.is_empty() || placeholder(v, None, false) {
        return false;
    }
    let low = v.to_lowercase();
    if matches!(
        low.as_str(),
        "password" | "pass" | "passwd" | "pwd" | "secret" | "user" | "username" | "changeme" | "admin" | "root"
    ) {
        return false;
    }
    !TEMPLATE.is_full_match(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::secrets::tests::V;

    #[test]
    #[allow(clippy::float_cmp, reason = "the entropy of one repeated character is exactly zero")]
    fn shannon_entropy_in_bits() {
        assert_eq!(shannon(""), 0.0);
        assert_eq!(shannon("aaaa"), 0.0);
        assert!((shannon("abab") - 1.0).abs() < 1e-12);
        assert!((shannon("abcd") - 2.0).abs() < 1e-12);
        assert!(shannon(V) > 4.5);
    }

    #[test]
    fn a_run_of_six_repeated_characters() {
        assert!(has_run6("abcccccc"));
        assert!(!has_run6("abccccc"));
        assert!(!has_run6("\n\n\n\n\n\n\n"), "newlines do not count");
        assert!(has_run6("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"));
    }

    #[test]
    fn placeholders_are_recognised() {
        for v in [
            "xxxxxxxxxxxxxxxx",
            "your_api_key_here",
            "<API_KEY>",
            "${API_KEY}",
            "sk_live_REDACTED",
            "AKIAIOSFODNN7EXAMPLE",
            "abababababababab", // too few distinct characters
            "q1w2e3ttttttr4",   // a run of six
        ] {
            assert!(placeholder(v, None, false), "{v}");
        }
        assert!(!placeholder(V, None, false));
        assert!(!placeholder("q1w2e3ttttttr4", None, true), "rep_ok tolerates runs");
    }

    #[test]
    fn entropy_ok_rejects_values_that_are_not_keys() {
        assert!(entropy_ok(V));
        for v in [
            "Zq8rT2mWx9LkP4v",                           // under 16 characters
            "1234567890123456789",                       // digits only
            "2024-05-17-10:30:00",                       // numeric punctuation
            "https://example.com/path/to/resource",      // a URL
            "/usr/local/share/app/config/settings.json", // a path
            "config/settings_production.json",           // a file name
            "MY_APP_SECRET_TOKEN",                       // an environment variable name
            "com.example.app.service.Config",            // a dotted name
            "aBcDeFgHiJkLmNoPqRsTuV",                    // letters only, under 24
        ] {
            assert!(!entropy_ok(v), "{v}");
        }
    }

    #[test]
    fn password_values() {
        assert!(pw_ok("Tr0ub4dor&3xyz"));
        assert!(pw_ok("Kx7#mQ2v"));
        for v in ["password", "Secret", "null", "hunter", "Hunter", "123", "Kx7#m", "********"] {
            assert!(!pw_ok(v), "{v}");
        }
    }
}
