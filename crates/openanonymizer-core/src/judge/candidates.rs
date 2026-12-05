//! The text shapes the judge scores: the digit runs, letter-and-digit tokens and street names no rule match
//! overlaps.
//!
//! The shapes carry no knowledge of any data set, only the forms personal numbers and street addresses take:
//! - a digit run (`judge.digit_run`) of at least six digits that is not a date or a time: 13 to 19 digits is a
//!   card length (ISO/IEC 7812), 7 to 15 digits with a separator or a leading `+` / `(` a phone shape (E.164 has at
//!   most 15 digits), anything else an identifier;
//! - a token of 6 to 20 letters and digits, with single `-` or `/` inside, holding both (document numbers);
//! - a capitalised name with a street-type word before, after or glued to it (`judge.street`).
//!
//! Overlapping shapes merge into one candidate, typed by the majority of their groups.
use crate::detectors::Match;
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{is_alphabetic, is_alphanumeric, is_digit, is_space};
use crate::text::Text;
use std::sync::LazyLock;

static DIGIT_RUN: LazyLock<Rx> = rule!("judge.digit_run");
static RUN_DATE: LazyLock<Rx> = rule!("judge.run_date");
static VALUE_IPV4: LazyLock<Rx> = rule!("judge.value_ipv4");
static VALUE_DATE: LazyLock<Rx> = rule!("judge.value_date");
static STREET: LazyLock<Rx> = LazyLock::new(|| crate::rules::alternation("judge.street"));

/// The fewest digits of a digit-run shape.
const MIN_RUN_DIGITS: usize = 6;
/// Payment-card lengths.
const CARD_DIGITS: std::ops::RangeInclusive<usize> = 13..=19;
/// Phone-number lengths.
const PHONE_DIGITS: std::ops::RangeInclusive<usize> = 7..=15;
/// A token is its first character and 5 to 19 more.
const TOKEN_MORE: std::ops::RangeInclusive<usize> = 5..=19;

/// The type a candidate would get.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    Id,
    Card,
    Phone,
    Address,
}

impl Group {
    /// The groups in tie-break order: of two groups with as many shapes in a candidate, the earlier one wins.
    const ORDER: [Group; 4] = [Group::Id, Group::Card, Group::Phone, Group::Address];

    /// The match type of the group.
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Group::Id => "ID",
            Group::Card => "CARD",
            Group::Phone => "PHONE",
            Group::Address => "ADDRESS",
        }
    }
}

/// A span for the judge: code-point offsets and the group it would be typed as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) group: Group,
}

/// The candidates of `text`, in text order: shapes no match of `taken` overlaps, merged where they overlap each
/// other, without those that hold no digit (an address excepted) or are an IPv4 address or a date.
#[must_use]
pub(crate) fn candidates(text: &Text, taken: &[Match]) -> Vec<Candidate> {
    let mut shapes: Vec<Candidate> =
        shapes(text).into_iter().filter(|c| !taken.iter().any(|m| c.start < m.end && m.start < c.end)).collect();
    shapes.sort_by(|a, b| (a.start, a.end, a.group.as_str()).cmp(&(b.start, b.end, b.group.as_str())));
    merge(&shapes).into_iter().filter(|c| is_kept(text, c)).collect()
}

/// The street-name shapes of `text` (`judge.street`), whether a rule match overlaps them or not.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn streets(text: &Text) -> Vec<(usize, usize)> {
    STREET.find_all(text, 0, text.len()).into_iter().map(|m| (m.start, m.end)).collect()
}

/// Every shape of `text`: the digit runs, then the tokens, then the street names, each in text order.
fn shapes(text: &Text) -> Vec<Candidate> {
    let mut out = digit_runs(text);
    out.extend(tokens(text));
    out.extend(STREET.find_all(text, 0, text.len()).into_iter().map(|m| Candidate {
        start: m.start,
        end: m.end,
        group: Group::Address,
    }));
    out
}

/// The digit-run shapes, typed by their digit count and separators.
fn digit_runs(text: &Text) -> Vec<Candidate> {
    let mut out = vec![];
    for m in DIGIT_RUN.find_all(text, 0, text.len()) {
        let run = text.slice(m.start, m.end);
        let digits = run.iter().filter(|&&c| is_digit(c)).count();
        if digits < MIN_RUN_DIGITS || RUN_DATE.is_full_match(text.sub(m.start, m.end)) {
            continue;
        }
        let group = if CARD_DIGITS.contains(&digits) {
            Group::Card
        } else if PHONE_DIGITS.contains(&digits) && is_phone_shaped(run) {
            Group::Phone
        } else {
            Group::Id
        };
        out.push(Candidate { start: m.start, end: m.end, group });
    }
    out
}

/// A run that starts with `+` or `(`, or has a separator inside.
fn is_phone_shaped(run: &[char]) -> bool {
    matches!(run.first(), Some('+' | '(')) || run.iter().any(|c| matches!(c, ' ' | '-' | '.' | '/' | '(' | ')'))
}

/// The letter-and-digit tokens: 6 to 20 characters from a letter or digit that follows none, letters and digits
/// with single `-` or `/` between them, ending before a character that is neither. Of the possible ends the
/// furthest is taken; a token holds at least one letter and one digit.
fn tokens(text: &Text) -> Vec<Candidate> {
    let ch = text.chars();
    let mut out = vec![];
    let mut i = 0;
    while i < ch.len() {
        let starts = is_alphanumeric(ch[i]) && (i == 0 || !is_alphanumeric(ch[i - 1]));
        match token_end(ch, i).filter(|_| starts) {
            Some(end) => {
                let t = &ch[i..end];
                if t.iter().any(|&c| is_digit(c)) && t.iter().any(|&c| is_alphabetic(c)) {
                    out.push(Candidate { start: i, end, group: Group::Id });
                }
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

/// The end of the longest token starting at `start`, if any.
fn token_end(ch: &[char], start: usize) -> Option<usize> {
    let mut end = None;
    let mut j = start + 1;
    for more in 1..=*TOKEN_MORE.end() {
        let joined = j < ch.len() && is_alphanumeric(ch[j]);
        let separated = j + 1 < ch.len() && matches!(ch[j], '-' | '/') && is_alphanumeric(ch[j + 1]);
        if !joined && !separated {
            break;
        }
        j += 1;
        if more >= *TOKEN_MORE.start() && !(j < ch.len() && is_alphanumeric(ch[j])) {
            end = Some(j);
        }
    }
    end
}

/// Shapes sorted by start, merged where they overlap; each merged span is typed by the majority of its shapes.
fn merge(shapes: &[Candidate]) -> Vec<Candidate> {
    let mut spans: Vec<(usize, usize, [usize; 4])> = vec![];
    for c in shapes {
        let k = Group::ORDER.iter().position(|&g| g == c.group).unwrap_or(0);
        match spans.last_mut() {
            Some(last) if c.start < last.1 => {
                last.1 = last.1.max(c.end);
                last.2[k] += 1;
            }
            _ => {
                let mut counts = [0; 4];
                counts[k] = 1;
                spans.push((c.start, c.end, counts));
            }
        }
    }
    spans.into_iter().map(|(start, end, counts)| Candidate { start, end, group: majority(counts) }).collect()
}

/// The group with the most shapes; a tie goes to the earlier group of [`Group::ORDER`].
fn majority(counts: [usize; 4]) -> Group {
    let mut best = 0;
    for k in 1..counts.len() {
        if counts[k] > counts[best] {
            best = k;
        }
    }
    Group::ORDER[best]
}

/// Whether a merged candidate goes to the judge: it holds a digit (addresses need none) and is not an IPv4
/// address or a date.
fn is_kept(text: &Text, c: &Candidate) -> bool {
    let chars = text.slice(c.start, c.end);
    let lo = chars.iter().take_while(|&&ch| is_space(ch)).count();
    let hi = chars.len() - chars[lo..].iter().rev().take_while(|&&ch| is_space(ch)).count();
    let value: String = chars[lo..hi].iter().collect();
    let has_digit = value.chars().any(is_digit);
    (c.group == Group::Address || has_digit) && !VALUE_IPV4.is_full_match(&value) && !VALUE_DATE.is_full_match(&value)
}
