//! E-mail addresses, also spelled out ("ana at example dot org") and in brackets; lower-cased values.

use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rules;
use crate::text::chars::is_alphabetic;
use crate::text::Text;
use crate::{rule, rx};
use std::collections::HashSet;
use std::sync::LazyLock;

static EMAIL: LazyLock<Rx> = rule!("email.rx_email");
static ASCII_EMAIL_CH: LazyLock<Rx> = rule!("email.ascii_email_ch");
static SPOKEN_EMAIL: LazyLock<Rx> = rule!("email.rx_email_spoken");
static BRACKETED_EMAIL: LazyLock<Rx> = rule!("email.rx_email_bracket");
static TLD_HEAD: LazyLock<Rx> = rule!("email.tld_head");
static NO_DOT_DOMAIN: LazyLock<Rx> = rule!("email.no_dot_domain");
static EMAIL_WORD: LazyLock<Rx> = rule!("email.email_word");
static SPOKEN_SEPARATOR: LazyLock<Rx> = rx!(r"[\s\x1c-\x1f.]");
static WHITESPACE_RUN: LazyLock<Rx> = rx!(r"[\s\x1c-\x1f]+");
static FILE_EXT: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("email.file_ext"));
static SPOKEN_NOT_LOCAL: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("email.spoken_not_local"));

/// A character the finder keeps at the edges of an address: an ASCII address character, a letter of a script
/// below Armenian, or a character of the Latin and Greek extended blocks (U+1E00 to U+1FFF).
fn address_char(c: char) -> bool {
    let t = Text::new(&c.to_string());
    ASCII_EMAIL_CH.find_anchored(&t, 0, 1).is_some()
        || is_alphabetic(c) && (c as u32) < 0x0530
        || (0x1E00..0x2000).contains(&(c as u32))
}

fn trim_email(text: &Text, a0: usize, b0: usize) -> (usize, usize) {
    let (mut a, mut b) = (a0, b0);
    let at = (a..b).find(|&k| text.ch(k) == '@').expect("an e-mail match holds an @");
    let local = text.slice(a, at);
    if local.iter().any(char::is_ascii_alphanumeric) && !local.iter().all(|&c| address_char(c)) {
        let mut i = local.len();
        while i > 0 && address_char(local[i - 1]) {
            i -= 1;
        }
        if i < local.len() {
            a += i;
        }
    }
    let dom = text.slice(at + 1, b);
    if dom.first().is_none_or(char::is_ascii) && !dom.iter().all(|&c| address_char(c)) {
        let mut j = 0;
        while j < dom.len() && address_char(dom[j]) {
            j += 1;
        }
        b = at + 1 + j;
    }
    if text.sub(a, a + 2) == "**" && text.sub(a + 2, a + 3) != "*" && b >= 2 && text.sub(b - 2, b) == "**" {
        a += 2;
        b -= 2;
    }
    while b > at + 1 && ".-".contains(text.ch(b - 1)) {
        b -= 1;
    }
    (a, b)
}

fn domain_ok(dom: &str) -> bool {
    let Some((_, tld)) = dom.rsplit_once('.') else { return false };
    if tld.chars().count() < 2 || !tld.chars().all(|c| is_alphabetic(c) || is_mark(c)) {
        return false;
    }
    !FILE_EXT.contains(&tld.to_lowercase())
}

/// Whether `c` is a combining mark (Unicode general category M).
fn is_mark(c: char) -> bool {
    static MARK: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\A\p{M}\z").expect("a valid Unicode class"));
    MARK.is_match(c.encode_utf8(&mut [0; 4]))
}

/// The e-mail addresses of `text`, trimmed of surrounding punctuation and checked for a plausible domain, then the
/// spelled-out ones ("ana at example dot org") and the bracketed ones (`ana [at] example.org`).
pub fn emails(text: &Text) -> Vec<Match> {
    let lowered = text.as_str().to_lowercase();
    let mut out = plain_emails(text, &lowered);
    out.extend(spoken_emails(text, &lowered));
    out.extend(bracketed_emails(text, &lowered));
    out
}

/// The addresses written with an `@`. `lowered` is the text in lower case.
///
/// # Panics
/// Never: every match of the e-mail rule holds an `@`, and a domain that fails the check holds a dot.
fn plain_emails(text: &Text, lowered: &str) -> Vec<Match> {
    if !text.as_str().contains('@') {
        return vec![];
    }
    let low = Text::new(lowered);
    let mut out = vec![];
    for m in EMAIL.find_all(text, 0, text.len()) {
        let (a, mut b) = trim_email(text, m.start, m.end);
        let at = (m.start..text.len()).find(|&k| text.ch(k) == '@').expect("an e-mail match holds an @");
        let mut dom = text.sub(at + 1, b).to_string();
        if dom.contains('.') && !domain_ok(&dom) {
            let dt = Text::new(&dom);
            let ri = dt.chars().iter().rposition(|&c| c == '.').expect("the domain holds a dot");
            if let Some(tld) = TLD_HEAD.find_anchored(&dt, ri + 1, dt.len()) {
                if tld.end - tld.start >= 2 {
                    b = at + 1 + tld.end;
                    dom = text.sub(at + 1, b).to_string();
                }
            }
        }
        let ok = a < at
            && at < b.saturating_sub(1)
            && (domain_ok(&dom)
                || dom.contains('*')
                || NO_DOT_DOMAIN.is_full_match(&dom) && EMAIL_WORD.find(&low, a.saturating_sub(40), a).is_some());
        if ok {
            out.push(Match::new(a, b, "EMAIL", text.sub(a, b).to_lowercase(), Reason::Pattern));
        }
    }
    out
}

/// The addresses spelled out with "dot" ("ana at example dot org"); the value is lower case with single spaces.
fn spoken_emails(text: &Text, lowered: &str) -> Vec<Match> {
    if ![" dot ", " punto ", "(dot)", "[dot]", "{dot}"].iter().any(|w| lowered.contains(w)) {
        return vec![];
    }
    let mut out = vec![];
    for m in SPOKEN_EMAIL.find_all(text, 0, text.len()) {
        let g = m.as_str(text).to_lowercase();
        let gt = Text::new(&g);
        let first = match SPOKEN_SEPARATOR.find(&gt, 0, gt.len()) {
            Some(x) => gt.sub(0, x.start).to_string(),
            None => g.clone(),
        };
        if SPOKEN_NOT_LOCAL.contains(&first) {
            continue;
        }
        out.push(Match::new(m.start, m.end, "EMAIL", WHITESPACE_RUN.replace_all(&g, " "), Reason::Pattern));
    }
    out
}

/// The addresses with a bracketed "at" ("ana [at] example.org"); the value is lower case without spaces.
fn bracketed_emails(text: &Text, lowered: &str) -> Vec<Match> {
    if !(lowered.contains("at}") || lowered.contains("at]") || lowered.contains("at)")) {
        return vec![];
    }
    BRACKETED_EMAIL
        .find_all(text, 0, text.len())
        .into_iter()
        .map(|m| {
            let g = m.as_str(text).to_lowercase();
            Match::new(m.start, m.end, "EMAIL", WHITESPACE_RUN.replace_all(&g, ""), Reason::Pattern)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email_spans(s: &str) -> Vec<(usize, usize, String)> {
        emails(&Text::new(s)).into_iter().map(|m| (m.start, m.end, m.value)).collect()
    }

    #[test]
    fn emails_are_found_and_lower_cased() {
        assert_eq!(
            email_spans("write to ana.example@example.org or bo@sub.example.co.uk."),
            [(9, 32, "ana.example@example.org".to_owned()), (36, 56, "bo@sub.example.co.uk".to_owned())]
        );
        assert_eq!(email_spans("mail ANA.Example@Example.ORG."), [(5, 28, "ana.example@example.org".to_owned())]);
        assert_eq!(email_spans("<a.b+tag@example.org>"), [(1, 20, "a.b+tag@example.org".to_owned())]);
    }

    #[test]
    fn email_shape_vetoes() {
        assert!(email_spans("name@example").is_empty(), "no dot in the domain");
        assert!(email_spans("not an email: a@b, @example.org").is_empty());
    }

    #[test]
    fn internationalised_emails_use_code_point_offsets() {
        let s = "\u{1f4e7} jos\u{e9}.m\u{fc}ller@ex\u{e4}mple.de";
        let got = email_spans(s);
        assert_eq!(got.len(), 1);
        assert_eq!(Text::new(s).sub(got[0].0, got[0].1), "jos\u{e9}.m\u{fc}ller@ex\u{e4}mple.de");
        assert_eq!(got[0].0, 2);
    }

    #[test]
    fn a_top_level_domain_may_have_combining_marks() {
        assert!(is_mark('\u{301}') && is_mark('\u{93e}') && !is_mark('a') && !is_mark('.'));
        assert!(domain_ok("example.\u{915}\u{949}\u{92e}"), "a Devanagari TLD with vowel signs");
    }
}
