//! The shape of a name at the start of a value: capitalised words or initials (with particles inside), words of a
//! script without letter case, or a run of Han, kana or Hangul characters. A name ends at a digit, at a word that
//! is not name-shaped, at the next field's label, at a wide gap or at the end of the value.
use super::labels::label_word;
use super::vocab::{collect, fold_word, is_han, skip_ws, uncased, VOCAB};

/// Conjunctions between the names of a list ("Anna Berg and Jo Lind"), folded.
const CONJUNCTIONS: &[&str] = &[
    "and", "und", "et", "y", "e", "i", "og", "och", "ja", "es", "si", "и", "і", "та", "και", "ve", "en", "a", "u",
    "ir", "un", "o",
];
/// Honorific and closing words written after a CJK name ("김민수 드림", "山田 様"): not part of it.
const CJK_SUFFIXES: &[&str] =
    &["드림", "올림", "배상", "より", "敬上", "拝", "様", "さま", "さん", "殿", "님", "씨", "先生", "女士", "小姐"];
/// The most titles before a name ("Prof. Dr. med. K. Hoffmann").
const MAX_TITLES: usize = 4;
const LEAD: &str = " \"'«“„‘*_";

fn is_stop(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            ',' | ';'
                | ':'
                | '：'
                | '('
                | ')'
                | '['
                | ']'
                | '|'
                | '/'
                | '<'
                | '>'
                | '"'
                | '“'
                | '”'
                | '«'
                | '»'
                | '„'
                | '!'
                | '?'
                | '¡'
                | '¿'
                | '！'
                | '？'
        )
}

/// Whether a colon follows at `i`, after optional spaces: the text before `i` is a label.
fn colon_at(ch: &[char], i: usize, b: usize) -> bool {
    let i = skip_ws(ch, i, b);
    i < b && (ch[i] == ':' || ch[i] == '：')
}

/// What a value starting with Han, kana or Hangul holds.
enum Han {
    /// No such run of two characters or more.
    Absent,
    /// The run is the next field's label.
    Label,
    /// A name.
    Name(usize, usize),
}

/// A Han, kana or Hangul name: 2 to 6 characters, optionally a space and 1 to 4 more.
fn han_name(ch: &[char], s: usize, b: usize) -> Han {
    let run = (s..b.min(s + 6)).take_while(|&i| is_han(ch[i])).count();
    if run < 2 {
        return Han::Absent;
    }
    let mut end = s + run;
    if end < b && (ch[end] == ' ' || ch[end] == '\u{3000}') {
        let more = (end + 1..b).take_while(|&i| is_han(ch[i])).count();
        let part: String = ch[end + 1..end + 1 + more].iter().collect();
        if (1..=4).contains(&more) && !colon_at(ch, end + 1 + more, b) && !CJK_SUFFIXES.contains(&part.as_str()) {
            end += 1 + more;
        }
    }
    if end - s > 9 || colon_at(ch, end, b) {
        return Han::Label;
    }
    Han::Name(s, end)
}

/// A capitalised word of letters (with `-`, `'`, `’` or `.` inside) of two characters or more.
fn capitalised(w: &[char]) -> bool {
    w.len() >= 2 && w[0].is_uppercase() && w.iter().all(|&c| c.is_alphabetic() || "-'’.".contains(c))
}

/// An initial: one upper-case letter and a dot.
fn initial(raw: &[char]) -> bool {
    raw.len() == 2 && raw[0].is_uppercase() && raw[0].is_alphabetic() && raw[1] == '.'
}

/// The tokens of `s..b`: runs of characters other than spaces and the punctuation of [`is_stop`].
fn tokens(ch: &[char], s: usize, b: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = s;
    while i < b {
        if is_stop(ch[i]) {
            i += 1;
            continue;
        }
        let a = i;
        while i < b && !is_stop(ch[i]) {
            i += 1;
        }
        out.push((a, i));
    }
    out
}

/// The name-shaped prefix of `a..b` (a title before it skipped), as absolute offsets.
pub(crate) fn name_prefix(ch: &[char], a: usize, b: usize) -> Option<(usize, usize)> {
    let start = (a..b).find(|&i| !LEAD.contains(ch[i])).unwrap_or(b);
    match han_name(ch, start, b) {
        Han::Absent => {}
        Han::Label => return None,
        Han::Name(s, e) => return Some((s, e)),
    }
    let voc = &*VOCAB;
    let (mut end, mut count, mut caps, mut titles) = (start, 0usize, 0usize, 0usize);
    let mut first: Option<(usize, usize)> = None;
    for (ts, te) in tokens(ch, start, b) {
        let raw = &ch[ts..te];
        let wlen = raw.len() - raw.iter().rev().take_while(|&&c| c == '.').count();
        let word = &raw[..wlen];
        let gap = &ch[end..ts];
        if gap.iter().any(|c| !c.is_whitespace())
            || (count + titles > 0 && (gap.contains(&'\n') || gap.contains(&'\t') || gap.len() > 1))
        {
            break;
        }
        let fw = fold_word(&collect(word));
        if count > 0 && (colon_at(ch, te, b) || label_word(&fw)) {
            break;
        }
        let text = collect(word);
        if count >= 2 && text.chars().all(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c)) {
            break;
        }
        if count == 0 && titles < MAX_TITLES && voc.honorifics.has_raw(&collect(raw)) && !uncased(&collect(raw)) {
            titles += 1;
            end = te;
            continue;
        }
        if capitalised(word) || initial(raw) {
            caps += 1;
        } else if !(uncased(&text) || (count > 0 && voc.particles.has(&fw))) {
            break;
        }
        first.get_or_insert((ts, te));
        count += 1;
        end = te;
        if raw.last() == Some(&'.') && word.len() >= 2 && !voc.honorifics.has_raw(&collect(raw)) {
            end -= 1;
            break;
        }
        if count >= 5 || (count >= 4 && uncased(&text)) {
            break;
        }
    }
    let (fs, fe) = first?;
    if caps == 0 && !uncased(&collect(&ch[fs..fe])) {
        return None;
    }
    Some((start, trim_particles(ch, start, end)))
}

/// `end` moved back over trailing particles ("Anna van" ends at "Anna").
fn trim_particles(ch: &[char], s: usize, mut end: usize) -> usize {
    loop {
        let Some(sp) = (s..end).rev().find(|&i| ch[i].is_whitespace()) else { return end };
        if !VOCAB.particles.has(&fold_word(&collect(&ch[sp + 1..end]))) {
            return end;
        }
        end = sp;
        while end > s && ch[end - 1].is_whitespace() {
            end -= 1;
        }
    }
}

/// The number of words of `a..b`.
pub(crate) fn word_count(ch: &[char], a: usize, b: usize) -> usize {
    tokens(ch, a, b).len()
}

/// A name after one to three lower-case lead-in words (relationship, rank or job) in a name field: "son Ahmed
/// Dahlberg", "professori Erkki Huttunen". The name must have two words.
pub(crate) fn after_lead_in(ch: &[char], a: usize, b: usize) -> Option<(usize, usize)> {
    let mut i = (a..b).find(|&k| !ch[k].is_whitespace())?;
    if !ch[i].is_lowercase() {
        return None;
    }
    for _ in 0..3 {
        if i >= b || !ch[i].is_alphabetic() || ch[i].is_uppercase() {
            break;
        }
        let word_end = (i..b).find(|&k| ch[k].is_whitespace() || ",;:".contains(ch[k])).unwrap_or(b);
        if word_end >= b || !ch[word_end].is_whitespace() {
            return None;
        }
        i = (word_end..b).find(|&k| !ch[k].is_whitespace()).unwrap_or(b);
    }
    let (start, end) = name_prefix(ch, i, b)?;
    (word_count(ch, start, end) >= 2).then_some((start, end))
}

/// Whether the name may end where `rest` starts: at the end of the field, a separator, a closing quote or bracket
/// with nothing after it, a sentence end, a wide gap, a digit, or the next field's label word.
pub(crate) fn ends_field(rest: &[char]) -> bool {
    let close = rest.iter().take_while(|&&c| "\"'”’»」』)]）*".contains(c)).count();
    let spaces = rest[close..].iter().take_while(|c| c.is_whitespace()).count();
    let at = close + spaces;
    let Some(&next) = rest.get(at) else { return true };
    if spaces >= 2 || rest[close..at].contains(&'\t') || ",;|/(（<[–—-、，；·•".contains(next) || next.is_numeric()
    {
        return true;
    }
    if ".!?。！".contains(next) && rest.get(at + 1).is_none_or(|c| c.is_whitespace()) {
        return true;
    }
    if (next == ':' || next == '：') && rest[at + 1..].iter().all(|c| c.is_whitespace()) {
        return true;
    }
    if spaces == 0 || close > 0 {
        return false;
    }
    let word: String = rest[at..].iter().take_while(|&&c| !c.is_whitespace() && !":：,;".contains(c)).collect();
    label_word(&fold_word(&word))
}

/// A list separator at `pos`: `,` `;` `、` or a conjunction between spaces. Returns where the next item starts.
fn list_separator(ch: &[char], pos: usize, end: usize) -> Option<usize> {
    let mut i = skip_ws(ch, pos, end);
    if i < end && ",;、，".contains(ch[i]) {
        i += 1;
    } else {
        let we = (i..end).find(|&k| ch[k].is_whitespace())?;
        let word = fold_word(&collect(&ch[i..we]));
        if i == pos || !CONJUNCTIONS.contains(&word.as_str()) {
            return None;
        }
        i = we;
    }
    Some(skip_ws(ch, i, end))
}

/// More names in the same field: "Witnesses: Anna Berg, Jo Lind and Ola Moe", "陶静（总监）、郑波".
pub(crate) fn list_continuation(ch: &[char], mut pos: usize, line_end: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    while pos < line_end {
        pos = skip_parenthesis(ch, pos, line_end);
        let Some(st) = list_separator(ch, pos, line_end) else { break };
        let Some((a, b)) = name_prefix(ch, st, line_end) else { break };
        if !ends_field(&ch[b..line_end]) || super::veto::not_a_name(ch, a, b, line_end) {
            break;
        }
        out.push((a, b));
        pos = b;
    }
    out
}

/// `pos` moved past a short parenthesis right after it ("陶静（总监）").
fn skip_parenthesis(ch: &[char], pos: usize, end: usize) -> usize {
    let i = (pos..end).find(|&k| !ch[k].is_whitespace()).unwrap_or(end);
    if i < end && (ch[i] == '(' || ch[i] == '（') {
        let close = (i + 1..end.min(i + 22)).find(|&k| ch[k] == ')' || ch[k] == '）');
        if let Some(c) = close {
            if c > i + 1 && !ch[i + 1..c].iter().any(|&x| "()（）\n".contains(x)) {
                return c + 1;
            }
        }
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Option<String> {
        let ch: Vec<char> = s.chars().collect();
        name_prefix(&ch, 0, ch.len()).map(|(a, b)| collect(&ch[a..b]))
    }

    #[test]
    fn names_are_capitalised_words() {
        assert_eq!(name("Ana María Ruiz, 34").as_deref(), Some("Ana María Ruiz"));
        assert_eq!(name("Dr. Ana Ruiz").as_deref(), Some("Dr. Ana Ruiz"));
        assert_eq!(name("Pieter de Vries").as_deref(), Some("Pieter de Vries"));
        assert_eq!(name("Anna van").as_deref(), Some("Anna"));
        assert_eq!(name("J. Smith").as_deref(), Some("J. Smith"));
        assert_eq!(name("Ana Ruiz. Next").as_deref(), Some("Ana Ruiz"));
        assert_eq!(name("佐藤健一"), Some("佐藤健一".to_owned()));
        assert_eq!(name("john smith"), None, "lower case");
        assert_eq!(name("Ana Ruiz  Age 34").as_deref(), Some("Ana Ruiz"), "a wide gap ends it");
        assert_eq!(name("Ana Ruiz Gender male").as_deref(), Some("Ana Ruiz"), "the next label ends it");
        assert_eq!(name("Room 12"), Some("Room".to_owned()), "a digit ends it");
    }

    #[test]
    fn field_ends_and_lead_ins() {
        let ends = |s: &str| ends_field(&s.chars().collect::<Vec<_>>());
        assert!(ends("") && ends(", 34") && ends(". Next") && ends("  x") && ends("\" ,"));
        assert!(!ends(" works here") && !ends("x"));
        let ch: Vec<char> = "son Ahmed Dahlberg".chars().collect();
        assert_eq!(after_lead_in(&ch, 0, ch.len()), Some((4, 18)));
    }
}
