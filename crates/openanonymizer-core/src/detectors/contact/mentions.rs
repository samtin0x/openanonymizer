//! Handles in running text: `@handle` mentions, and bare letters-and-digits handles ("petrav41").
use super::shape::{all_generic, any_org, words_of};
use super::{add_username, brand_before, Taken};
use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rules;
use crate::text::chars::{all_digits, is_alphabetic, is_decimal, is_lower, is_space, is_upper};
use crate::text::Text;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::LazyLock;

/// `@handle`, not inside an e-mail address, a path or a key=value pair.
static AT: LazyLock<Rx> = crate::rule!("contact.at");
/// Broadcast mentions, code annotations and decorators, CSS at-rules, npm dist-tags.
static AT_NOT: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("contact.at_not"));
/// A time, a size or a number after `@` ("@10:30", "@2x").
static AT_NUMBER: LazyLock<Rx> = crate::rule!("contact.at_number");
/// A code-looking text: a line ending in `{ } ;`, or a line opening with a keyword.
static CODEISH: LazyLock<Rx> = crate::rule!("contact.codeish");
/// Spaces to the end of the line.
static LINE_END: LazyLock<Rx> = crate::rule!("contact.line_end");
/// Letters and 2-4 digits, optionally inside an `x...x` frame.
static BARE: LazyLock<Rx> = crate::rule!("contact.bare");
/// Infrastructure, product, encoding and media names that take a number (vlan10, python311, covid19 ...).
static BARE_STEMS: LazyLock<Rx> = crate::rule!("contact.bare_stems");

/// The comment markers a code annotation may follow on its line.
const COMMENT_MARKS: [&str; 4] = ["*", "/**", "//", "#"];

pub(super) fn at_handles(text: &Text, folded: &Text, taken: &mut Taken, out: &mut Vec<Match>) {
    if !text.as_str().contains('@') {
        return;
    }
    let ch = text.chars();
    let codeish = OnceCell::new();
    let is_code = || *codeish.get_or_init(|| CODEISH.is_match(text));
    for m in AT.find_all(text, 0, text.len()) {
        let Some((hs, he)) = m.group(1) else { continue };
        let h = text.sub(hs, he);
        let (a, b) = (m.start, m.end);
        let next = ch.get(b).copied();
        if next.is_none_or(|c| c == '(' || c == '/')
            || next == Some('.') && ch.get(b + 1).is_some_and(char::is_ascii_alphabetic)
        {
            continue; // a decorator call, an npm scope, an e-mail-like domain (or the end of the text)
        }
        let lowered = h.to_lowercase();
        if AT_NOT.contains(&lowered) || all_digits(h.chars()) || AT_NUMBER.is_full_match(&lowered) {
            continue;
        }
        if !h.chars().any(is_alphabetic) || h.chars().count() < 2 {
            continue;
        }
        let words = words_of(&lowered, |c| c == '.' || c == '_' || is_decimal(c));
        if all_generic(&words) || any_org(&words) {
            continue; // @handle2031, @test_user, @acme_support: a placeholder, demo or team account
        }
        let before = text.sub(text.line_start(a), a).trim_matches(is_space);
        let first_lower = h.chars().next().is_some_and(is_lower);
        if (before.is_empty() || COMMENT_MARKS.contains(&before)) && !first_lower && is_code() {
            continue; // a Java / TypeScript annotation opening a code line
        }
        if (COMMENT_MARKS.contains(&before) || before == "///") && AT_NOT.contains(&lowered) {
            continue;
        }
        let first_upper = h.chars().next().is_some_and(is_upper);
        if is_code() && before.is_empty() && LINE_END.find_anchored(text, b, text.len()).is_some() && first_upper {
            continue;
        }
        if brand_before(folded, a) {
            continue;
        }
        add_username(out, taken, text, a, b, Reason::Pattern);
    }
}

pub(super) fn bare_handles(text: &Text, taken: &mut Taken, out: &mut Vec<Match>) {
    for m in BARE.find_all(text, 0, text.len()) {
        let Some((a, b)) = m.group(1) else { continue };
        let h = text.sub(a, b);
        let framed = h.starts_with('x') && h.ends_with('x');
        let core = if framed && h.chars().count() > 6 { &h[1..h.len() - 1] } else { h };
        let letters = &core[..core.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(core.len())];
        if BARE_STEMS.is_match_at_start(letters) || BARE_STEMS.is_match_at_start(letters.trim_end_matches('s')) {
            continue;
        }
        if letters.len() < 4 && !framed {
            continue;
        }
        if all_generic(&words_of(core, |c| c.is_ascii_digit())) {
            continue;
        }
        add_username(out, taken, text, a, b, Reason::Shape);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn names(s: &str) -> Vec<String> {
        run(s).into_iter().filter(|(_, k)| *k == "USERNAME").map(|(v, _)| v).collect()
    }

    #[test]
    fn mentions() {
        assert_eq!(names("thanks @ilse_v for the tip"), ["@ilse_v"]);
        assert!(names("ping @here and @channel now").is_empty(), "broadcast mentions");
        assert!(names("mail anna@posteo.de today").is_empty(), "an e-mail address");
        assert!(names("import @angular/core now").is_empty(), "an npm scope");
        assert!(names("meet @10:30 ok").is_empty(), "a time");
        assert!(names("cc @acme_support ok").is_empty(), "a team account");
        assert!(names("ends with @ilse_v").is_empty(), "the end of the text");
    }

    #[test]
    fn annotations_in_code() {
        assert!(names("class A {\n@Override\npublic void run() {}\n}").is_empty());
    }

    #[test]
    fn bare_handles() {
        assert_eq!(names("ask petrav41 about it"), ["petrav41"]);
        assert_eq!(names("then xzbru7302x said"), ["xzbru7302x"]);
        assert!(names("on vlan10 and python311 and covid19").is_empty(), "infrastructure and product names");
        assert!(names("see abc12 there").is_empty(), "three letters are too few");
        assert!(names("user123 here").is_empty(), "a demo account");
    }
}
