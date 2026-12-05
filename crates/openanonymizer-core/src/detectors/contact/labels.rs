//! Usernames after a label: `username: x`, `"login": "x"`, "Benutzername `x_1`", "Instagram: x", "friend request from
//! x.y" ...
use super::shape::{handle_shape, Shape};
use super::{add_username, domainish, Taken, HANDLE};
use crate::detectors::{Match, Reason};
use crate::matching::hash::FxSet;
use crate::matching::{CharSet, Rx, RxMatch};
use crate::rules;
use crate::text::chars::{is_alphanumeric, is_lower};
use crate::text::Text;
use aho_corasick::{AhoCorasick, AhoCorasickKind, Anchored, Input, MatchKind, StartKind};
use regex_syntax::hir::literal::{ExtractKind, Extractor, Literal};
use std::collections::HashSet;
use std::sync::LazyLock;

/// A username label (the platform names in group `plat`), on the folded text.
static LABEL: LazyLock<Rx> = crate::rule!("contact.label");
/// A word start of a Latin, Greek or Cyrillic word: the characters it starts with, and those that may not stand
/// before it (the class and the lookbehind of `contact.word_start`, tested in code).
static WORD_START: LazyLock<(CharSet, CharSet)> = LazyLock::new(|| {
    let spec = rules::spec("contact.word_start");
    (class_of(spec.regex.as_deref().unwrap_or_default()), class_of(&spec.before[0].regex))
});
/// A character of a script written without spaces (`contact.non_spaced`).
static NON_SPACED: LazyLock<CharSet> =
    LazyLock::new(|| class_of(rules::spec("contact.non_spaced").regex.as_deref().unwrap_or_default()));
/// The first one or two folded characters of every label: the label rule runs only where one begins.
static PREFIXES: LazyLock<LabelStarts> = LazyLock::new(|| {
    let mut starts = LabelStarts::default();
    for p in rules::words::<Vec<String>>("contact.label_prefixes") {
        let mut c = p.chars();
        match (c.next(), c.next()) {
            (Some(a), None) => starts.one.insert(a),
            (Some(a), Some(b)) => starts.two.insert((a, b)),
            _ => false,
        };
    }
    starts
});
/// The literal prefixes (up to 8 bytes) every match of the label rule starts with: a start where none occurs
/// cannot match, so the rule is not tried there. None when they cannot be listed.
static LITERALS: LazyLock<Option<AhoCorasick>> = LazyLock::new(|| {
    let regex = rules::spec("contact.label").regex.as_deref()?;
    let hir = regex_syntax::ParserBuilder::new().utf8(true).unicode(true).build().parse(regex).ok()?;
    let seq =
        Extractor::new().kind(ExtractKind::Prefix).limit_class(64).limit_total(4000).limit_literal_len(8).extract(&hir);
    let lits = seq.literals()?;
    if lits.iter().any(|l| l.as_bytes().is_empty()) {
        return None;
    }
    let lits: Vec<&[u8]> = lits.iter().map(Literal::as_bytes).collect();
    AhoCorasick::builder()
        .match_kind(MatchKind::Standard)
        .start_kind(StartKind::Anchored)
        .kind(Some(AhoCorasickKind::DFA))
        .build(lits)
        .ok()
});
/// The rest of a code key after the label: `usuari_app=`, `user_login:`, `nickName`.
static KEY_TAIL: LazyLock<Rx> = crate::rule!("contact.key_tail");
/// `:`, `=`, `=>`, `->` with optional quotes and brackets.
static SEPARATOR: LazyLock<Rx> = crate::rule!("contact.sep");
/// What may follow a handle.
static HANDLE_END: LazyLock<Rx> = crate::rule!("contact.handle_end");
/// An account or role word (account, member, seller, "posted by" ...): it takes only a clearly handle-shaped value.
static WEAK_LABEL: LazyLock<Rx> = crate::rule!("contact.weak_label");
/// A lower-case phrase going on after the value.
static STOP_AFTER: LazyLock<Rx> = crate::rule!("contact.stop_after");
/// A non-space word of running text.
static WORD: LazyLock<Rx> = crate::rule!("contact.word");
/// Generic nouns that take a handle only right after them ("user token" is not a user).
static NEXT_ONLY: LazyLock<Rx> = crate::rule!("contact.next_only");

/// The label prefixes of one and of two characters.
#[derive(Default)]
struct LabelStarts {
    one: FxSet<char>,
    two: FxSet<(char, char)>,
}

/// How far running text after a label is read for the handle.
const PROSE_SPAN: usize = 90;
/// A word of that text starting later than this is not the label's.
const PROSE_START: usize = 40;
/// Characters stripped around a word of running text.
const QUOTES: &str = "\"'«»„“”‚‘’()[]（）「」『』【】";
const PUNCTUATION: &str = ".,;:!?。、，；：！？،؛";

pub(super) fn find(text: &Text, folded: &Text, taken: &mut Taken, out: &mut Vec<Match>) {
    for m in label_hits(folded) {
        let label = folded.sub(m.start, m.end);
        let platform = m.named("plat").map(|(a, b)| folded.sub(a, b));
        let mut e = m.end;
        if let Some(k) = KEY_TAIL.find_anchored(text, e, text.len()) {
            e = e.max(k.end);
        }
        let span = if let Some(sep) = SEPARATOR.find_anchored(text, e, text.len()) {
            field_value(text, sep.end, label, platform)
        } else if platform.is_some() {
            None
        } else {
            prose_value(text, e, label)
        };
        let Some((a, b, prose)) = span else { continue };
        if !prose && b < text.len() && text.ch(b) == '@' {
            continue; // an e-mail address
        }
        add_username(out, taken, text, a, b, Reason::Context);
    }
}

fn class_of(class: &str) -> CharSet {
    CharSet::parse(class, false).unwrap_or_else(|| panic!("{class} is not a one-character class"))
}

/// The labels in `folded`: anchored at each word start that begins some label, then at each character of a script
/// written without spaces.
fn label_hits(folded: &Text) -> Vec<RxMatch> {
    let ch = folded.chars();
    let (starts, not_before) = &*WORD_START;
    let mut hits = vec![];
    let mut seen = HashSet::new();
    for (i, &c) in ch.iter().enumerate() {
        if starts.has(c) && (i == 0 || !not_before.has(ch[i - 1])) {
            if let Some(m) = label_at(folded, i) {
                seen.insert(i);
                hits.push(m);
            }
        }
    }
    for (i, &c) in ch.iter().enumerate() {
        if NON_SPACED.has(c) && !seen.contains(&i) {
            hits.extend(label_at(folded, i));
        }
    }
    hits
}

/// The label starting at `i`, if a label begins with its first one or two characters.
fn label_at(folded: &Text, i: usize) -> Option<RxMatch> {
    let ch = folded.chars();
    let pair = ch.get(i + 1).is_some_and(|&b| PREFIXES.two.contains(&(ch[i], b)));
    if !(pair || PREFIXES.one.contains(&ch[i])) {
        return None;
    }
    if !may_start_label(folded.as_str().as_bytes(), folded.byte(i)) {
        return None;
    }
    LABEL.find_anchored(folded, i, folded.len())
}

/// Whether a label may start at byte `at` of `hay`: one of the label rule's literal prefixes starts there.
pub(super) fn may_start_label(hay: &[u8], at: usize) -> bool {
    LITERALS.as_ref().is_none_or(|l| l.find(Input::new(hay).span(at..hay.len()).anchored(Anchored::Yes)).is_some())
}

/// The handle after a `:` / `=` separator ending at `p`; `(start, end, false)`.
fn field_value(text: &Text, p: usize, label: &str, platform: Option<&str>) -> Option<(usize, usize, bool)> {
    let hm = HANDLE.find_anchored(text, p, text.len())?;
    HANDLE_END.find_anchored(text, hm.end, text.len())?;
    let h = text.sub(hm.start, hm.end);
    let shape = handle_shape(h);
    if shape == Shape::None {
        return None;
    }
    if platform.is_some_and(|p| p.starts_with("session")) && !session_id(h) {
        return None; // a Session messenger ID is 66 hex digits from 05; "session_id=" in a log is a web session
    }
    if shape == Shape::Word {
        if platform.is_some() || WEAK_LABEL.is_full_match(label) {
            return None; // "Konto: siehe Rückseite": an account or role word takes only a handle-shaped value
        }
        // a plain word only as the whole field value ("user: anna"), not a phrase
        let quoted = matches!(text.ch(p - 1), '"' | '\'');
        let b = hm.end;
        let phrase = b + 1 < text.len() && text.ch(b) == ' ' && is_lower(text.ch(b + 1));
        if STOP_AFTER.find_anchored(text, b, text.len()).is_some() || !quoted && phrase {
            return None;
        }
    }
    Some((hm.start, hm.end, false))
}

/// A Session messenger ID: `05` and 64 hex digits.
fn session_id(h: &str) -> bool {
    h.len() == 66 && h.starts_with("05") && h[2..].chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

/// A clearly handle-shaped word among the first words after a label in running text, on the same line;
/// `(start, end, true)`.
fn prose_value(text: &Text, e: usize, label: &str) -> Option<(usize, usize, bool)> {
    let seg_end = (e + PROSE_SPAN).min(text.line_end(e));
    let max_words = if NEXT_ONLY.is_full_match(label) { 2 } else { 6 };
    let mut words = 0;
    for wm in WORD.find_all(text, e, seg_end) {
        if wm.start - e > PROSE_START || words >= max_words {
            break;
        }
        let raw = text.sub(wm.start, wm.end);
        if raw.chars().any(is_alphanumeric) {
            words += 1;
        }
        let w = raw.trim_matches(|c| QUOTES.contains(c)).trim_end_matches(|c| PUNCTUATION.contains(c));
        if w.is_empty() || w != w.to_lowercase() || domainish(w) {
            continue;
        }
        if handle_shape(w) == Shape::Handle && HANDLE.is_full_match(w) {
            let off = wm.start + raw[..raw.find(w).unwrap_or(0)].chars().count();
            return Some((off, off + w.chars().count(), true));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn names(s: &str) -> Vec<String> {
        run(s).into_iter().filter(|(_, k)| *k == "USERNAME").map(|(v, _)| v).collect()
    }

    #[test]
    fn a_field_value() {
        assert_eq!(names("username: ilsevogel"), ["ilsevogel"]);
        assert_eq!(names(r#"{"login": "marta_k92"}"#), ["marta_k92"]);
        assert_eq!(names("Benutzername = j.novak"), ["j.novak"]);
        assert_eq!(names("Instagram: ana.vibes"), ["ana.vibes"]);
        assert_eq!(names("user_login: tom_h"), ["tom_h"], "the key's tail");
    }

    #[test]
    fn a_plain_word_needs_a_whole_field() {
        assert!(names("user: anna went home").is_empty(), "a phrase");
        assert!(names("Konto: siehe hinten").is_empty(), "an account word takes only a handle");
        assert!(names("IG: anna").is_empty(), "a platform takes only a handle");
        assert_eq!(names("Instagram: anna"), ["anna"], "a platform's full name is a label like any other");
        assert!(names("user: admin").is_empty(), "a system account");
    }

    #[test]
    fn running_text_needs_a_handle_shape() {
        assert_eq!(names("Login erfolgreich für marta_k92 heute"), ["marta_k92"]);
        assert!(names("Login erfolgreich für Marta heute").is_empty());
        assert_eq!(names("friend request from ilse.vogel"), ["ilse.vogel"]);
    }

    #[test]
    fn e_mails_and_web_sessions_stay() {
        assert!(names("user: marta_k92@").is_empty());
        assert!(names("session_id=abcdef12x").is_empty());
    }

    #[test]
    fn a_label_in_a_script_without_spaces() {
        assert_eq!(names("用户名：wang_li88"), ["wang_li88"]);
    }
}
