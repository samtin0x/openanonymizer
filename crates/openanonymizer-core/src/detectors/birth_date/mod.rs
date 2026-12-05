//! Dates of birth (`DATE_OF_BIRTH`). Only a date the text says is someone's birth date is masked, never an ordinary
//! date.
//!
//! The candidates are the dates of `dates.rs`. Context decides, in this order:
//!
//! 1. a date-of-birth label before the date (DOB, date of birth, geb., né(e) le, fecha de nacimiento, data ur.,
//!    生年月日, 생년월일, जन्म तिथि, วันเกิด...), in the same field or ending the line above, a structured key or a
//!    JSON label / value pair;
//! 2. a birth verb or birthday noun before or after it ("was born", "nació", 生まれ, "cumpleaños"), unless its
//!    subject is an organisation or a thing ("the company was born on ...", "the project's birthday"), or the cue is
//!    part of a quoted title; a birthday date must be at least a year old;
//! 3. a table column headed by a birth label, a dialogue answer to a birth-date question, or the "personal
//!    details" of a person (a date at least ten years old on the same line);
//! 4. an age stated next to the date that agrees with it ("45 years old, 12.03.1980").
//!
//! The strict rule switches add nothing: an unlabelled date is never a birth date.
mod dates;
mod layout;

use crate::cues::Cues;
use crate::detectors::{Detector, Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars::{is_digit, parse_decimal};
use crate::text::Text;
use dates::{dates, windows, DateSpan};
use layout::{dialogue_answer, gap_ok, json_pair, only_punct, quoted, sentence_end, speaker, Tables};
use openanonymizer_stdnum::Date;
use std::cell::OnceCell;
use std::sync::LazyLock;

type LazyRx = LazyLock<Rx>;

/// The date a birth-date value reads as (the longest date in it), on `today`.
pub(crate) fn date_of(value: &str, today: Date) -> Option<Date> {
    let text = Text::new(value);
    let folded = Text::new(&crate::text::fold::fold(value));
    dates(&text, &folded, today).into_iter().max_by_key(|d| d.end - d.start).map(|d| d.date)
}

pub(super) static LABEL: LazyRx = rule!("birth_date.label");
pub(super) static VERB: LazyRx = rule!("birth_date.verb");
pub(super) static BIRTHDAY: LazyRx = rule!("birth_date.birthday");
static ORG: LazyRx = rule!("birth_date.org");
static IDENTITY: LazyRx = rule!("birth_date.identity");
static FR_NE: LazyRx = rule!("birth_date.fr_ne");
static AGE: LazyRx = rule!("birth_date.age");
static CLAUSE_BREAK: LazyRx = rule!("birth_date.clause_break");
static FIELD_MARKS: LazyLock<String> = LazyLock::new(|| rules::words("birth_date.field_marks"));

/// How far before a date (on its line and the two above) and after it the cues are searched.
const CUE_REACH_BEFORE: usize = 300;
const CUE_REACH_AFTER: usize = 60;
/// The longest gap between a label and its date.
const LABEL_GAP: usize = 60;
/// The longest gap between a birth verb or birthday noun and the date after / before it.
const VERB_GAP_BEFORE: usize = 50;
const VERB_GAP_AFTER: usize = 30;
/// How far before a birth verb its subject is looked for.
const SUBJECT_REACH: usize = 45;
/// The longest gap between "personal details" and the date.
const IDENTITY_GAP: usize = 60;
/// How far from a date a stated age is looked for.
const AGE_REACH: usize = 40;
/// The longest line tail between a label ending its line and a speaker's answer on the next.
const ANSWER_TAIL: usize = 26;

/// Why a date is a birth date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Label,
    Verb,
    Birthday,
    Structured,
    Age,
}

/// The cue spans around the candidates (folded text offsets).
struct CueHits<'t> {
    labels: Vec<(usize, usize)>,
    verbs: Vec<(usize, usize)>,
    birthdays: Vec<(usize, usize)>,
    identities: Vec<(usize, usize)>,
    /// The organisation and thing words, found on first use (most texts never need them).
    orgs: OnceCell<Vec<(usize, usize)>>,
    text: &'t Text,
    folded: &'t Text,
    windows: Vec<(usize, usize)>,
    cands: &'t [DateSpan],
}

impl CueHits<'_> {
    /// The organisation and thing words of the windows (none without a label, verb or birthday noun), except a
    /// month name that is one ("23 kwietnia 1977").
    fn orgs(&self) -> &[(usize, usize)] {
        self.orgs.get_or_init(|| {
            if self.labels.is_empty() && self.verbs.is_empty() && self.birthdays.is_empty() {
                return vec![];
            }
            let mut orgs = hits_in(&ORG, self.folded, self.text, &self.windows, false);
            // the candidates are in order and do not overlap: only the first that ends after `a` can overlap `a..b`
            let cands = self.cands;
            orgs.retain(|&(a, b)| {
                let i = cands.partition_point(|c| c.end <= a);
                !cands.get(i).is_some_and(|c| b > c.start)
            });
            orgs
        })
    }
}

/// The date-of-birth finder.
#[derive(Debug)]
pub struct BirthDates;

impl Detector for BirthDates {
    fn name(&self) -> &'static str {
        "birth_date"
    }

    fn find(&self, text: &Text, cues: &Cues, _taken: &[Match]) -> Vec<Match> {
        find(text, cues)
    }
}

/// The `DATE_OF_BIRTH` matches of `text` (`cues.folded` is its folded copy).
pub fn find(text: &Text, cues: &Cues) -> Vec<Match> {
    if text.len() < 6 || !text.chars().iter().any(|&c| is_digit(c)) {
        return vec![];
    }
    let f = &cues.folded;
    let cands = dates(text, f, cues.today);
    if cands.is_empty() {
        return vec![];
    }
    let hits = cue_hits(text, f, &cands);
    let mut tables = Tables::default();
    let mut out = vec![];
    for (i, c) in cands.iter().enumerate() {
        let prev_end = if i > 0 { cands[i - 1].end } else { 0 };
        let next_start = cands.get(i + 1).map_or(text.len(), |n| n.start);
        let Some(why) = why(text, f, c, (prev_end, next_start), &hits, &mut tables, cues.today) else { continue };
        let reason = if why == Why::Structured { Reason::Structured } else { Reason::Context };
        out.push(Match::new(c.start, c.end, "DATE_OF_BIRTH", text.sub(c.start, c.end), reason));
    }
    out
}

/// The cue windows: from the start of the line two above each date (at most 300 characters back) to 60
/// characters after it ("Q?\n\nA: date").
fn cue_windows(text: &Text, cands: &[DateSpan]) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let spans: Vec<(usize, usize)> = cands
        .iter()
        .map(|c| {
            // the newlines are only looked for as far back as the window may reach
            let lo = c.start.saturating_sub(CUE_REACH_BEFORE);
            let mut ls = c.start;
            let mut start = lo;
            for _ in 0..3 {
                match ch[lo..ls].iter().rposition(|&x| x == '\n') {
                    Some(p) => {
                        start = lo + p + 1;
                        ls = lo + p;
                    }
                    None => {
                        start = lo;
                        break;
                    }
                }
            }
            (start, c.end)
        })
        .collect();
    windows(&spans, text.len(), 0, CUE_REACH_AFTER)
}

/// The matches of `rx` in the windows. With `check_ne`, a French "né(e) le" must carry its accent in the original
/// text (the negation "ne" folds to the same letters).
fn hits_in(rx: &Rx, f: &Text, text: &Text, wins: &[(usize, usize)], check_ne: bool) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for &(a, b) in wins {
        for m in rx.find_all(f, a, b) {
            if check_ne && FR_NE.is_full_match(m.as_str(f)) && !matches!(text.sub(m.start + 1, m.start + 2), "é" | "É")
            {
                continue;
            }
            out.push((m.start, m.end));
        }
    }
    out
}

fn cue_hits<'t>(text: &'t Text, f: &'t Text, cands: &'t [DateSpan]) -> CueHits<'t> {
    let windows = cue_windows(text, cands);
    CueHits {
        labels: hits_in(&LABEL, f, text, &windows, true),
        verbs: hits_in(&VERB, f, text, &windows, true),
        birthdays: hits_in(&BIRTHDAY, f, text, &windows, false),
        identities: hits_in(&IDENTITY, f, text, &windows, false),
        orgs: OnceCell::new(),
        text,
        folded: f,
        windows,
        cands,
    }
}

/// An organisation or thing word inside `a..b`. `orgs` are in order and do not overlap, so the first one that
/// starts at or after `a` is the one that ends first.
fn org_within(orgs: &[(usize, usize)], a: usize, b: usize) -> bool {
    orgs.get(orgs.partition_point(|&(s, _)| s < a)).is_some_and(|&(_, e)| e <= b)
}

/// The cue spans of `hits` (in order, not overlapping) that end at or after `from` and start at or before `to`.
fn hits_between(hits: &[(usize, usize)], from: usize, to: usize) -> &[(usize, usize)] {
    let lo = hits.partition_point(|&(_, b)| b < from);
    let hi = hits.partition_point(|&(a, _)| a <= to).max(lo);
    &hits[lo..hi]
}

/// The age of someone born on `born`, today.
fn age_on(born: Date, today: Date) -> i64 {
    let years = i64::from(today.0) - i64::from(born.0);
    years - i64::from((today.1, today.2) < (born.1, born.2))
}

/// Why the date `c` is a birth date; `prev_end..next_start` reaches from the date before it to the date after it.
fn why(
    text: &Text,
    f: &Text,
    c: &DateSpan,
    (prev_end, next_start): (usize, usize),
    hits: &CueHits<'_>,
    tables: &mut Tables,
    today: Date,
) -> Option<Why> {
    let (s, e) = (c.start, c.end);
    if labelled(f, s, prev_end, hits) {
        return Some(Why::Label);
    }
    if let Some(why) = birth_word(text, f, c, prev_end, next_start, hits, today) {
        return Some(why);
    }
    if tables.table_header(text, f, s) {
        return Some(Why::Structured);
    }
    if !(hits.labels.is_empty() && hits.verbs.is_empty()) {
        let cues: Vec<(usize, usize)> = hits.labels.iter().chain(&hits.verbs).copied().collect();
        if dialogue_answer(text, s, e, &cues) {
            return Some(Why::Label);
        }
    }
    if i64::from(c.date.0) <= i64::from(today.0) - 10 && personal_details(text, f, s, prev_end, hits) {
        return Some(Why::Label);
    }
    age_agrees(f, s, e, c.date, today).then_some(Why::Age)
}

/// A label before the date, after the previous date: in the same field, or ending the line above a speaker's
/// answer ("Date of birth:\nA: 14.03.1982").
fn labelled(f: &Text, s: usize, prev_end: usize, hits: &CueHits<'_>) -> bool {
    hits_between(&hits.labels, prev_end, s).iter().any(|&(_, b)| {
        if b > s || b < prev_end || org_within(hits.orgs(), b, s) {
            return false; // "the birthday of our project is ...", "date of birth of the company"
        }
        let gap = f.sub(b, s);
        if gap_ok(gap, LABEL_GAP, true, true) {
            return true;
        }
        let mut parts = gap.split('\n');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(head), Some(tail), None) => tail.chars().count() <= ANSWER_TAIL && only_punct(head) && speaker(tail),
            _ => false,
        }
    })
}

/// A birth verb or birthday noun around the date whose subject is a person.
fn birth_word(
    text: &Text,
    f: &Text,
    c: &DateSpan,
    prev_end: usize,
    next_start: usize,
    hits: &CueHits<'_>,
    today: Date,
) -> Option<Why> {
    let (s, e) = (c.start, c.end);
    let kinds = [(Why::Verb, &hits.verbs), (Why::Birthday, &hits.birthdays)];
    for (kind, list) in kinds {
        if kind == Why::Birthday && i64::from(c.date.0) > i64::from(today.0) - 1 {
            continue; // a party date is no birth date
        }
        for &(a, b) in hits_between(list, prev_end, next_start) {
            let (ok, lo, hi) = if a <= s && e <= b {
                (true, a, b) // the verb is split around the date
            } else if b <= s && b >= prev_end {
                let gap = f.sub(b, s);
                (gap_ok(gap, VERB_GAP_BEFORE, false, true) || json_pair(gap), a, e)
            } else if a >= e && a <= next_start {
                let gap = f.sub(e, a);
                (gap_ok(gap, VERB_GAP_AFTER, false, false) && !CLAUSE_BREAK.is_match_str(gap), s, b)
            } else {
                continue;
            };
            if !ok || quoted(text, a, b) {
                continue;
            }
            if !person_subject(text, f, lo, hi, hits.orgs()) {
                continue;
            }
            return Some(kind);
        }
    }
    None
}

/// No organisation or thing word in the clause of the cue and date at `lo..hi`: from the last field mark (at most 45
/// characters back on the line) to just after it.
fn person_subject(text: &Text, f: &Text, lo: usize, hi: usize, orgs: &[(usize, usize)]) -> bool {
    let (ls, le) = text.line_bounds(lo);
    let w0 = ls.max(lo.saturating_sub(SUBJECT_REACH));
    let marks = FIELD_MARKS.as_str();
    let cut = f.slice(w0, lo).iter().rposition(|&c| marks.contains(c)).map(|i| w0 + i + 1);
    !org_within(orgs, cut.map_or(w0, |c| c.max(w0)), le.min(hi + 1))
}

/// `Your identification details: <name>, <date>` on one line, no sentence end in between.
fn personal_details(text: &Text, f: &Text, s: usize, prev_end: usize, hits: &CueHits<'_>) -> bool {
    hits_between(&hits.identities, prev_end, s).iter().any(|&(_, b)| {
        let between = text.sub(b, s);
        prev_end <= b
            && b <= s
            && s - b <= IDENTITY_GAP
            && !between.contains('\n')
            && !sentence_end(f.sub(b, s))
            && !org_within(hits.orgs(), b, s)
    })
}

/// An age stated next to the date (on its line) that agrees with it to a year.
fn age_agrees(f: &Text, s: usize, e: usize, born: Date, today: Date) -> bool {
    let (ls, le) = f.line_bounds(s);
    let real = age_on(born, today);
    AGE.find_all(f, ls.max(s.saturating_sub(AGE_REACH)), le.min(e + AGE_REACH)).iter().any(|m| {
        if m.start < e && m.end > s {
            return false;
        }
        let age = m.named("age").or_else(|| m.named("age2")).and_then(|(a, b)| parse_decimal(f.sub(a, b)));
        age.is_some_and(|age| (real - age).abs() <= 1)
    })
}

#[cfg(test)]
mod tests;
