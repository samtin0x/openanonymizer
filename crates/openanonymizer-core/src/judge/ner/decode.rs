//! The decoder of the name tagger: tagged tokens to people, organisations and places (the steps of the module
//! documentation of [`super`]), as the model's reference decoder decodes them.
//!
//! A token's score on a head is `s = 1 - P(O)` in single precision; an entity's score is the mean of its tokens'
//! scores in double precision, and the threshold test is in double precision. The character classes are those the
//! reference defines:
//! - a *letter* is of general category `L*` or `Nl`, or one of the circled, parenthesised and squared Latin letters
//!   (`So` with `Other_Alphabetic`); a *word character* is a letter, a mark (`M*`), `'`, `’` (U+2019), `-` or `‐`
//!   (U+2010);
//! - an *unspaced* character lies in a block of the Han, Hiragana, Katakana, Hangul, Thai, Lao, Khmer or Myanmar
//!   scripts ([`UNSPACED`]);
//! - white space is what Python's `str.isspace` takes: `\p{White_Space}` and the separators U+001C to U+001F; the
//!   gaps between the parts of a name allow only `' '` and `'\t'`.
use super::{Entity, EntityKind, NerThresholds, Part, Tagged};
use crate::detectors::NamePartKind;
use crate::rules;
use crate::text::chars::in_ranges;
use std::collections::HashSet;
use std::sync::LazyLock;

const O: u8 = 0;
const B: u8 = 1;
const I: u8 = 2;

/// The words that join a given and a family name when they stand alone between them, in lower case.
static PARTICLES: LazyLock<HashSet<String>> =
    LazyLock::new(|| rules::words::<Vec<String>>("ner.particles").into_iter().map(|w| w.to_lowercase()).collect());

/// The letters of `So` with `Other_Alphabetic`: circled, parenthesised and squared Latin letters.
const SYMBOL_LETTERS: &str = r"\x{24B6}-\x{24E9}\x{1F130}-\x{1F149}\x{1F150}-\x{1F169}\x{1F170}-\x{1F189}";

static LETTER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(r"\A[\p{{L}}\p{{Nl}}{SYMBOL_LETTERS}]\z")).expect("a valid Unicode class")
});

static WORD_CHAR: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(r"\A[\p{{L}}\p{{Nl}}\p{{M}}'\x{{2019}}\-\x{{2010}}{SYMBOL_LETTERS}]\z"))
        .expect("a valid Unicode class")
});

/// The blocks of the scripts written without spaces between words (inclusive code-point ranges, sorted).
pub const UNSPACED: &[(u32, u32)] = &[
    (0x0E00, 0x0E7F),   // Thai
    (0x0E80, 0x0EFF),   // Lao
    (0x1000, 0x109F),   // Myanmar
    (0x1100, 0x11FF),   // Hangul Jamo
    (0x1780, 0x17FF),   // Khmer
    (0x19E0, 0x19FF),   // Khmer Symbols
    (0x2E80, 0x2FDF),   // CJK Radicals Supplement, Kangxi Radicals
    (0x3005, 0x3007),   // ideographic iteration mark, closing mark, number zero
    (0x3021, 0x3029),   // Hangzhou numerals
    (0x3038, 0x303B),   // Hangzhou numerals, vertical iteration mark, masu mark
    (0x3041, 0x309F),   // Hiragana
    (0x30A0, 0x30FF),   // Katakana
    (0x3130, 0x318F),   // Hangul Compatibility Jamo
    (0x31F0, 0x31FF),   // Katakana Phonetic Extensions
    (0x3400, 0x4DBF),   // CJK Extension A
    (0x4E00, 0x9FFF),   // CJK Unified Ideographs
    (0xA960, 0xA97F),   // Hangul Jamo Extended-A
    (0xA9E0, 0xA9FF),   // Myanmar Extended-B
    (0xAA60, 0xAA7F),   // Myanmar Extended-A
    (0xAC00, 0xD7FF),   // Hangul Syllables, Hangul Jamo Extended-B
    (0xF900, 0xFAFF),   // CJK Compatibility Ideographs
    (0xFF66, 0xFF9F),   // halfwidth Katakana
    (0xFFA0, 0xFFDC),   // halfwidth Hangul
    (0x1B000, 0x1B16F), // Kana Supplement, Kana Extended-A, Small Kana Extension
    (0x20000, 0x3FFFF), // CJK Extensions B to H, CJK Compatibility Ideographs Supplement
];

/// Leading characters a snapped span loses.
const LEADING: [char; 4] = ['\'', '\u{2019}', '-', '\u{2010}'];
/// Trailing characters a snapped span loses (after a possessive).
const TRAILING: [char; 8] = ['\'', '\u{2019}', '-', '\u{2010}', '.', ',', ';', ':'];

/// Whether `c` is a letter: general category `L*` or `Nl`, or a circled, parenthesised or squared Latin letter.
#[must_use]
pub fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    LETTER.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Whether `c` belongs to a word when a span snaps to whole words: a letter, a mark, an apostrophe or a hyphen.
#[must_use]
pub fn is_word_char(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic() || c == '\'' || c == '-';
    }
    WORD_CHAR.is_match(c.encode_utf8(&mut [0; 4]))
}

/// Whether `c` lies in a block of a script written without spaces, where a span keeps its token bounds.
#[must_use]
pub fn is_unspaced(c: char) -> bool {
    !c.is_ascii() && in_ranges(UNSPACED, c)
}

/// White space as Python's `str.isspace` reads it.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// The span `start..end` of `chars` snapped to whole words and trimmed (step 5), or None when nothing is left.
///
/// Unless its first character is unspaced, the start moves left over word characters; unless its last is, the end
/// moves right over them. Then it loses leading apostrophes and hyphens, a possessive `'s` or `’s` after a letter,
/// trailing apostrophes, hyphens and `.,;:`, and white space on both sides.
#[must_use]
pub fn snap(chars: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
    let end = end.min(chars.len());
    if start >= end {
        return None;
    }
    let (mut a, mut b) = (start, end);
    if !is_unspaced(chars[a]) {
        while a > 0 && is_word_char(chars[a - 1]) {
            a -= 1;
        }
    }
    if !is_unspaced(chars[b - 1]) {
        while b < chars.len() && is_word_char(chars[b]) {
            b += 1;
        }
    }
    while a < b && LEADING.contains(&chars[a]) {
        a += 1;
    }
    if b >= a + 3
        && matches!(chars[b - 2], '\'' | '\u{2019}')
        && matches!(chars[b - 1], 's' | 'S')
        && is_letter(chars[b - 3])
    {
        b -= 2;
    }
    while a < b && TRAILING.contains(&chars[b - 1]) {
        b -= 1;
    }
    while a < b && is_space(chars[a]) {
        a += 1;
    }
    while a < b && is_space(chars[b - 1]) {
        b -= 1;
    }
    (a < b).then_some((a, b))
}

/// What [`decode`] finds in a tagged text.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Decoded {
    /// Every person, organisation and place before the thresholds (steps 1 to 8), by start.
    pub entities: Vec<Entity>,
    /// The people, and the organisations when asked for, that pass the thresholds and the overlap rule (steps 9
    /// and 10), by start.
    pub kept: Vec<Entity>,
}

/// The entities of the tagged text `tagged` of `chars` (steps 1 to 10): those that pass `thresholds` are kept,
/// organisations only when `organizations` is on. The engine always passes true; the switch is the model contract's,
/// so that parity checks compare both settings with the Python reference.
#[must_use]
pub fn decode(chars: &[char], tagged: &Tagged, thresholds: NerThresholds, organizations: bool) -> Decoded {
    let head = |name: &str| tagged.heads.iter().position(|h| h == name);
    let (mut given, given_s) = head_tags(tagged, head("GIVEN"));
    let (mut family, family_s) = head_tags(tagged, head("FAMILY"));
    for i in 0..given.len() {
        if given[i] != O && family[i] != O {
            if given_s[i] < family_s[i] {
                given[i] = O;
            } else {
                family[i] = O;
            }
        }
    }
    let entities_of = |tags: &mut Vec<u8>, s: &[f32]| {
        repair(tags);
        snapped(chars, runs(tagged, tags, s))
    };
    let mut parts: Vec<(Run, NamePartKind)> = vec![];
    for (tags, s, kind) in [(&mut given, &given_s, NamePartKind::Given), (&mut family, &family_s, NamePartKind::Family)]
    {
        parts.extend(entities_of(tags, s).into_iter().map(|r| (r, kind)));
    }
    let mut entities = persons(chars, parts);
    for (name, kind) in [("ORG", EntityKind::Organization), ("LOC", EntityKind::Location)] {
        let (mut tags, s) = head_tags(tagged, head(name));
        entities.extend(entities_of(&mut tags, &s).into_iter().map(|r| r.entity(kind)));
    }
    entities.sort_by_key(|e| (e.start, e.end, e.kind));
    let kept = kept(&entities, tagged, thresholds, organizations);
    Decoded { entities, kept }
}

/// An entity of one head: its span, and the sum and count of its tokens' scores.
#[derive(Clone, Copy, Debug)]
struct Run {
    start: usize,
    end: usize,
    sum: f64,
    tokens: u32,
}

impl Run {
    /// The mean score of its tokens.
    fn score(self) -> f64 {
        self.sum / f64::from(self.tokens)
    }

    fn entity(self, kind: EntityKind) -> Entity {
        Entity { start: self.start, end: self.end, kind, score: self.score(), parts: vec![] }
    }
}

/// The tag (the most probable, the first on a tie) and the score `1 - P(O)` of every token on head `h`; a head the
/// tagger does not have tags every token `O`.
fn head_tags(tagged: &Tagged, h: Option<usize>) -> (Vec<u8>, Vec<f32>) {
    tagged
        .tokens
        .iter()
        .map(|t| {
            let p = h.and_then(|h| t.probs.get(h)).copied().unwrap_or([1.0, 0.0, 0.0]);
            let tag = if p[1] > p[0] && p[1] >= p[2] {
                B
            } else if p[2] > p[0] && p[2] > p[1] {
                I
            } else {
                O
            };
            (tag, 1.0 - p[0])
        })
        .unzip()
}

/// BIO repair: an `I` whose previous token is `O` (or that comes first) becomes `B`.
fn repair(tags: &mut [u8]) {
    let mut prev = O;
    for t in tags {
        if *t == I && prev == O {
            *t = B;
        }
        prev = *t;
    }
}

/// The entities of a repaired tag sequence: each `B` with the `I`s after it.
fn runs(tagged: &Tagged, tags: &[u8], s: &[f32]) -> Vec<Run> {
    let mut out = vec![];
    let mut current: Option<Run> = None;
    for ((t, &tag), &score) in tagged.tokens.iter().zip(tags).zip(s) {
        match (tag, current.as_mut()) {
            (I, Some(r)) => {
                r.end = t.end;
                r.sum += f64::from(score);
                r.tokens += 1;
            }
            (B, _) => {
                out.extend(current.take());
                current = Some(Run { start: t.start, end: t.end, sum: f64::from(score), tokens: 1 });
            }
            _ => out.extend(current.take()),
        }
    }
    out.extend(current);
    out
}

/// The runs snapped to words, then merged where they overlap (step 5).
fn snapped(chars: &[char], runs: Vec<Run>) -> Vec<Run> {
    let mut v: Vec<Run> = runs
        .into_iter()
        .filter_map(|r| snap(chars, r.start, r.end).map(|(start, end)| Run { start, end, ..r }))
        .collect();
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Run> = vec![];
    for r in v {
        match out.last_mut() {
            Some(last) if r.start < last.end => {
                last.end = last.end.max(r.end);
                last.sum += r.sum;
                last.tokens += r.tokens;
            }
            _ => out.push(r),
        }
    }
    out
}

/// The people the given and family names make (step 6): each part joins the person of the part before it when
/// [`joins`] says so.
fn persons(chars: &[char], mut parts: Vec<(Run, NamePartKind)>) -> Vec<Entity> {
    let order = |k: NamePartKind| u8::from(k == NamePartKind::Family);
    parts.sort_by_key(|&(r, k)| (r.start, r.end, order(k)));
    let mut out: Vec<Entity> = vec![];
    let mut last: Option<Part> = None;
    for (r, kind) in parts {
        let part = Part { start: r.start, end: r.end, kind };
        match (out.last_mut(), last) {
            (Some(p), Some(prev)) if joins(chars, prev.kind, prev.end, r.start, kind) => {
                p.end = p.end.max(r.end);
                p.score = p.score.max(r.score());
                p.parts.push(part);
            }
            _ => out.push(Entity {
                start: r.start,
                end: r.end,
                kind: EntityKind::Person,
                score: r.score(),
                parts: vec![part],
            }),
        }
        last = Some(part);
    }
    out
}

/// Whether a part that starts at `next` continues the part of `prev` that ends at `end`: they touch or overlap, or
/// the gap between them is only spaces or tabs, one hyphen, a particle between spaces or tabs, or a comma and
/// spaces or tabs from a family name to a given name.
fn joins(chars: &[char], prev: NamePartKind, end: usize, next: usize, kind: NamePartKind) -> bool {
    if next <= end {
        return true;
    }
    let gap = &chars[end..next];
    let blank = |c: &char| matches!(c, ' ' | '\t');
    if gap.iter().all(blank) || matches!(gap, ['-' | '\u{2010}']) {
        return true;
    }
    if gap[0] == ',' && gap.len() > 1 && gap[1..].iter().all(blank) {
        return prev == NamePartKind::Family && kind == NamePartKind::Given;
    }
    let lead = gap.iter().take_while(|c| blank(c)).count();
    let trail = gap.iter().rev().take_while(|c| blank(c)).count();
    if lead == 0 || trail == 0 || lead + trail >= gap.len() {
        return false;
    }
    let word = &gap[lead..gap.len() - trail];
    !word.iter().any(|c| c.is_whitespace()) && PARTICLES.contains(&word.iter().collect::<String>().to_lowercase())
}

/// The entities that pass their threshold and the overlap rule (steps 9 and 10), by start, end and type. Of a
/// person and an organisation that overlap, an entity stays only when it beats every rival of the other type: the
/// longer, then the higher score, then the organisation.
fn kept(entities: &[Entity], tagged: &Tagged, thresholds: NerThresholds, organizations: bool) -> Vec<Entity> {
    let emits = |h: &str| tagged.emit.iter().any(|e| e == h);
    let persons = emits("GIVEN") || emits("FAMILY");
    let orgs = organizations && emits("ORG");
    let cands: Vec<&Entity> = entities
        .iter()
        .filter(|e| match e.kind {
            EntityKind::Person => persons,
            EntityKind::Organization => orgs,
            EntityKind::Location => false,
        })
        .filter(|e| thresholds.of(e.kind).is_some_and(|t| e.score >= t))
        .collect();
    let beats = |x: &Entity, y: &Entity| {
        let (lx, ly) = (x.end - x.start, y.end - y.start);
        match (lx.cmp(&ly), x.score.total_cmp(&y.score)) {
            (std::cmp::Ordering::Equal, std::cmp::Ordering::Equal) => x.kind == EntityKind::Organization,
            (std::cmp::Ordering::Equal, by_score) => by_score.is_gt(),
            (by_length, _) => by_length.is_gt(),
        }
    };
    let mut out: Vec<Entity> = cands
        .iter()
        .filter(|x| {
            cands.iter().filter(|y| y.kind != x.kind && x.start < y.end && y.start < x.end).all(|y| beats(x, y))
        })
        .map(|&x| x.clone())
        .collect();
    out.sort_by(|a, b| (a.start, a.end, a.kind.as_str()).cmp(&(b.start, b.end, b.kind.as_str())));
    out
}
