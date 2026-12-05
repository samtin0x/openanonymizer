//! Chat and transcript speakers (`[10:02] Anna Berg: ...`, `<anna> ...`, `Anna  10:02`), only in a timestamped
//! chat or in a transcript whose speakers alternate and talk in sentences, and the author of a quoted e-mail
//! ("On 3 May, Anna Berg <a@b.c> wrote:"). Role speakers ("Agent", "Customer", "Q") take part in a transcript but
//! are not names.
use super::fields::lines;
use super::labels::{label_word, words, Label, LABELS};
use super::shape::name_prefix;
use super::veto::{rejected, role_word};
use super::vocab::{fold_word, is_unspaced, uncased, VOCAB};
use crate::matching::hash::{FxMap, FxSet};
use crate::matching::{RuleSpec, Rx};
use crate::rules;
use crate::text::Text;
use aho_corasick::AhoCorasick;
use std::sync::LazyLock;

static SPEAKER: LazyLock<Rx> = crate::rule!("person.speaker");
static SPEAKER_IRC: LazyLock<Rx> = crate::rule!("person.speaker_irc");
static SPEAKER_HEADER: LazyLock<Rx> = crate::rule!("person.speaker_header");
static DIALOGUE_LINE: LazyLock<Rx> = crate::rule!("person.dialogue_line");
/// The author line of a quoted e-mail, ending in one of the `person.quote_verbs`: "On 3 May, Anna Berg
/// <anna@example.org> wrote:", "Erdős Bence írta (...):".
static QUOTE_LINE: LazyLock<Rx> = LazyLock::new(|| {
    let verbs: Vec<String> = QUOTE_VERBS.1.iter().map(|v| regex_syntax::escape(v)).collect();
    let regex = format!(
        r"\s*(?:[^\n]{{0,60}}?,\s+)?(?P<n>[^\s,<>()\d][^,<>()\n\d]{{1,40}}?)\s*(?:<[^>\n]{{3,60}}>|\([^)\n]{{0,40}}\))?\s+(?:{})",
        verbs.join("|")
    );
    crate::observe::in_family("module rules", || {
        Rx::from_spec(&RuleSpec::regex(&regex).ignore_case().followed_by(r"(?:[^\p{L}\p{N}_]|$)"))
    })
});
/// The verbs of a quote line, as a case-insensitive gate and as a list.
static QUOTE_VERBS: LazyLock<(AhoCorasick, Vec<String>)> = LazyLock::new(|| {
    let verbs: Vec<String> = rules::words("person.quote_verbs");
    let gate = AhoCorasick::builder().ascii_case_insensitive(true).build(&verbs).expect("the quote verbs compile");
    (gate, verbs)
});

/// Leading and trailing white space removed.
trait TrimChars {
    fn trim_ascii_like(&self) -> &Self;
}

impl TrimChars for [char] {
    fn trim_ascii_like(&self) -> &[char] {
        let s = self.iter().position(|c| !c.is_whitespace()).unwrap_or(self.len());
        let e = self.iter().rposition(|c| !c.is_whitespace()).map_or(s, |e| e + 1);
        &self[s..e]
    }
}

/// The number of lines that `pred` accepts, given each line's characters.
fn count_lines(text: &Text, pred: impl Fn(&[char]) -> bool) -> usize {
    text.chars().split(|&c| c == '\n').filter(|line| pred(line)).count()
}

/// Whether the text may hold speaker turns worth scanning: two lines with a clock time (`10:02`, `10.02`) or an IRC
/// nick (`<anna>`), or a text before a colon that starts two lines (the same speaker twice).
fn may_hold_turns(text: &Text) -> bool {
    let clock = |w: &[char]| w[0].is_ascii_digit() && (w[1] == ':' || w[1] == '.') && w[2].is_ascii_digit();
    let marked = |line: &[char]| line.windows(3).any(clock) || (line.contains(&'<') && line.contains(&'>'));
    if count_lines(text, marked) >= 2 {
        return true;
    }
    let mut keys: FxSet<&[char]> = FxSet::default();
    text.chars().split(|&c| c == '\n').any(|line| {
        let Some(colon) = line.iter().position(|&c| is_colon(c)) else { return false };
        colon <= 48 && !keys.insert(line[..colon].trim_ascii_like())
    })
}

fn is_colon(c: char) -> bool {
    c == ':' || c == '：'
}

/// A line with a colon.
fn has_colon(line: &[char]) -> bool {
    line.iter().any(|&c| is_colon(c))
}

/// One speaker turn.
struct Turn {
    span: Option<(usize, usize)>,
    /// The speaker as written (with a parenthesis or role around the name).
    nick: (usize, usize),
    key: String,
    timestamped: bool,
    sentence: bool,
    role: bool,
}

/// A chat turn: a sentence of three or more mostly alphabetic words (not "08.05 och 17.30"), and no e-mail header
/// value.
pub(crate) fn utterance(v: &str) -> bool {
    if v.contains('@') || (v.contains('<') && v.contains('>')) {
        return false;
    }
    let t = v.trim_start();
    if t.chars().next().is_some_and(|c| c.is_ascii_digit() || c.is_numeric()) {
        return false;
    }
    if v.chars().any(is_unspaced) {
        return v.chars().filter(|c| c.is_alphabetic()).count() >= 4;
    }
    let ws: Vec<&str> = words(v).collect();
    let alpha = ws.iter().filter(|w| w.chars().any(char::is_alphabetic) && !w.chars().any(char::is_numeric)).count();
    alpha >= 3 && alpha * 10 >= ws.len() * 7
}

fn is_role(core: &str, nick: &str) -> bool {
    let v = &*VOCAB;
    let label = Label::new(nick);
    LABELS.matching(&label) != 0
        || v.generic_labels.has(&label.joined())
        || label_word(&fold_word(core))
        || rejected(core, "")
        || words(core).map(fold_word).any(|w| v.addressees.has(&w) || v.speaker_roles.has(&w) || role_word(&w))
}

/// The turn on one line, if it opens with a speaker.
fn turn(text: &Text, (ls, le): (usize, usize)) -> Option<Turn> {
    let ch = text.chars();
    let line = &ch[ls..le];
    let colon = has_colon(line);
    let angle = line.contains(&'<') && line.contains(&'>');
    let clock = line.windows(2).any(|w| w[0].is_ascii_digit() && (w[1] == ':' || w[1] == '.'));
    let rules =
        [(&*SPEAKER, true, false, colon), (&*SPEAKER_IRC, false, false, angle), (&*SPEAKER_HEADER, false, true, clock)];
    for (rx, colon_rule, header, possible) in rules {
        if !possible {
            continue;
        }
        let Some(m) = rx.find_anchored(text, ls, le) else { continue };
        let (na, nb) = m.named("n")?;
        let nick = text.sub(na, nb);
        let timestamped = header || m.named("ts").is_some() || m.named("ts2").is_some();
        let after = if colon_rule {
            let rest = text.sub(nb, le);
            rest.split_once([':', '：']).map_or(rest, |(_, r)| r).to_owned()
        } else {
            text.sub(nb, le).to_owned()
        };
        let sentence = utterance(&after);
        let n_words = words(nick).count();
        let trimmed_end = nb - nick.chars().rev().take_while(|c| c.is_whitespace()).count();
        if let Some((a, b)) = name_prefix(ch, na, nb).filter(|&(_, b)| b == trimmed_end && n_words <= 3) {
            let key = text.sub(a, b).to_owned();
            return Some(Turn { span: Some((a, b)), nick: (na, nb), key, timestamped, sentence, role: false });
        }
        if n_words <= 2 && words(nick).any(|w| VOCAB.speaker_roles.has(&fold_word(w))) {
            let key = fold_word(nick);
            return Some(Turn { span: None, nick: (na, nb), key, timestamped, sentence, role: true });
        }
        return None;
    }
    None
}

/// The speakers' names: every named speaker of a timestamped chat (two timestamped turns or more), or of a
/// transcript where at least two speakers take two turns or more, the turns alternate and every speaker talks in
/// sentences.
fn speakers(text: &Text) -> Vec<(usize, usize)> {
    if !may_hold_turns(text) {
        return vec![];
    }
    let mut turns: Vec<Turn> = lines(text.chars()).into_iter().filter_map(|l| turn(text, l)).collect();
    if turns.len() < 2 {
        return vec![];
    }
    let timestamped = turns.iter().filter(|t| t.timestamped).count() >= 2;
    if !timestamped && !transcript(&turns) {
        return vec![];
    }
    for t in turns.iter_mut().filter(|t| !t.role) {
        let (a, b) = t.span.unwrap_or(t.nick);
        t.role = is_role(text.sub(a, b), text.sub(t.nick.0, t.nick.1));
    }
    if !turns.iter().any(|t| !t.role) {
        return vec![];
    }
    let named = |t: &Turn| t.span.filter(|_| !t.role);
    if timestamped {
        return turns.iter().filter(|t| t.timestamped).filter_map(named).collect();
    }
    let count = counts(&turns);
    let participants: Vec<&str> = count.iter().filter(|(_, c)| c.0 >= 2).map(|(k, _)| *k).collect();
    let mut keep: FxSet<&str> =
        participants.iter().copied().filter(|k| count[k].1 >= 1 && count[k].1 * 2 >= count[k].0).collect();
    if turns.iter().any(|t| t.role && participants.contains(&t.key.as_str())) {
        keep.retain(|k| !(words(k).count() == 1 && (uncased(k) || k.chars().any(is_unspaced))));
    }
    turns.iter().filter(|t| keep.contains(t.key.as_str())).filter_map(named).collect()
}

/// Turns and sentences per speaker.
fn counts(turns: &[Turn]) -> FxMap<&str, (usize, usize)> {
    let mut count: FxMap<&str, (usize, usize)> = FxMap::default();
    for t in turns {
        let e = count.entry(t.key.as_str()).or_default();
        e.0 += 1;
        e.1 += usize::from(t.sentence);
    }
    count
}

/// A transcript: two speakers or more with two turns each, every one of them speaking in sentences, and turns that
/// alternate at least twice.
fn transcript(turns: &[Turn]) -> bool {
    let count = counts(turns);
    let participants: Vec<&(usize, usize)> = count.values().filter(|c| c.0 >= 2).collect();
    let alternations = turns.windows(2).filter(|w| w[0].key != w[1].key).count();
    participants.len() >= 2 && alternations >= 2 && participants.iter().all(|c| c.1 >= 1)
}

/// The author of a quoted e-mail: "On 3 May, Anna Berg <anna@example.org> wrote:", "Erdős Bence írta".
fn quote_authors(text: &Text) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let mut out = vec![];
    if !QUOTE_VERBS.0.is_match(text.as_str()) {
        return out;
    }
    for (ls, le) in lines(ch) {
        if !QUOTE_VERBS.0.is_match(text.sub(ls, le)) {
            continue;
        }
        let Some(m) = QUOTE_LINE.find_anchored(text, ls, le) else { continue };
        let Some((na, nb)) = m.named("n") else { continue };
        let nick = text.sub(na, nb);
        let trimmed_end = nb - nick.chars().rev().take_while(|c| c.is_whitespace()).count();
        if let Some((a, b)) = name_prefix(ch, na, nb) {
            if b == trimmed_end && words(nick).count() <= 4 && !rejected(text.sub(a, b), "") {
                out.push((a, b));
            }
        }
    }
    out
}

/// The names of the speakers and quoted authors in `text`.
pub(crate) fn speaker_names(text: &Text) -> Vec<(usize, usize)> {
    let mut out = speakers(text);
    out.extend(quote_authors(text));
    out
}

/// The labels that open speaker turns: a label that starts two lines or more, one of them with an utterance, in a
/// text with two such speakers or more. A form field carries one short value; a transcript turn carries a sentence.
pub(crate) fn dialogue_labels(text: &Text) -> FxSet<String> {
    if count_lines(text, has_colon) < 4 {
        return FxSet::default();
    }
    let mut turns: FxMap<String, (usize, usize)> = FxMap::default();
    let ch = text.chars();
    for (ls, le) in lines(ch) {
        if !has_colon(&ch[ls..le]) {
            continue;
        }
        let Some(m) = DIALOGUE_LINE.find_anchored(text, ls, le) else { continue };
        let (Some((la, lb)), Some((va, vb))) = (m.named("l"), m.named("v")) else { continue };
        if words(text.sub(la, lb)).count() > 3 {
            continue;
        }
        let e = turns.entry(fold_word(text.sub(la, lb).trim())).or_default();
        e.0 += 1;
        let v = text.sub(va, vb).trim();
        let n = words(v).count();
        let spoken = n >= 4 || (n >= 1 && v.ends_with(['?', '!', '？', '！', '…'])) || interjection(v);
        e.1 += usize::from(spoken);
    }
    let spk: FxSet<String> = turns.into_iter().filter(|(_, (n, u))| *n >= 2 && *u >= 1).map(|(k, _)| k).collect();
    if spk.len() >= 2 {
        spk
    } else {
        FxSet::default()
    }
}

/// "Fine, thanks": a word, then `,` or `!` and a space.
fn interjection(v: &str) -> bool {
    let w: String = v.chars().take_while(|c| c.is_alphabetic()).collect();
    let rest = &v[w.len()..];
    !w.is_empty() && (rest.starts_with(", ") || rest.starts_with("! "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &str) -> Vec<String> {
        let t = Text::new(s);
        speaker_names(&t).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
    }

    #[test]
    fn timestamped_chats() {
        let chat = "[09:12] Lucía Fernández: ¿llegas a tiempo?\n[09:13] Marcos: sí, cinco minutos\n[09:13] Lucía Fernández: vale";
        assert_eq!(names(chat), ["Lucía Fernández", "Marcos", "Lucía Fernández"]);
    }

    #[test]
    fn roles_and_leaflets_are_not_speakers() {
        let bot =
            "Bot: Hi! How can I help you today?\nUser: I want to change my delivery address.\nBot: Sure, I can help \
                   with that.\nUser: Same street, different flat number.";
        assert!(names(bot).is_empty());
        assert!(names("Start: Parkplatz Nord\nGipfel: 47.5 N\nStart: 08.05\nGipfel: 12.30").is_empty());
    }

    #[test]
    fn transcripts_of_named_speakers() {
        let t = "Anna: Are you coming to the meeting later?\nBen: Yes, I will be there soon.\nAnna: Great, see you there then.\nBen: See you in a bit then.";
        assert_eq!(names(t), ["Anna", "Ben", "Anna", "Ben"]);
        assert_eq!(names("On 3 May 2026, Anna Berg <anna@example.org> wrote:\n> hi"), ["Anna Berg"]);
    }
}
