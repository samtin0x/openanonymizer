//! Where a cue and a date sit relative to each other: the gap between them, quoted titles, table columns and
//! dialogue turns.
use super::{BIRTHDAY, LABEL, VERB};
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars::{is_alphabetic, is_space};
use crate::text::Text;
use std::collections::HashMap;
use std::sync::LazyLock;

type LazyRx = LazyLock<Rx>;

static ONLY_PUNCT: LazyRx = rule!("birth_date.only_punct");
static JSON_PAIR: LazyRx = rule!("birth_date.json_pair");
static SENTENCE_END: LazyRx = rule!("birth_date.sentence_end");
static ANSWER_BREAK: LazyRx = rule!("birth_date.answer_break");
static KEYISH: LazyRx = rule!("birth_date.keyish");
static VALUE_KEY: LazyRx = rule!("birth_date.value_key");
static SPEAKER: LazyRx = rule!("birth_date.speaker");
static KV_LINE: LazyRx = rule!("birth_date.kv_line");
static FIXED_CELL: LazyRx = rule!("birth_date.fixed_cell");
static WIDE_GAP: LazyRx = rule!("birth_date.wide_gap");
static HEADER_ABBR: LazyRx = rule!("birth_date.header_abbr");
static JSON_AFTER: LazyRx = rule!("birth_date.json_after");
static OPEN_QUOTES: LazyLock<String> = LazyLock::new(|| rules::words("birth_date.open_quotes"));
static CLOSE_QUOTES: LazyLock<String> = LazyLock::new(|| rules::words("birth_date.close_quotes"));

/// The column delimiters of a table row, tried in this order; two spaces stand for fixed-width columns.
const DELIMITERS: [&str; 5] = [";", "\t", "|", ",", "  "];
/// How many lines above a row its header is looked for.
const HEADER_LINES: usize = 40;

/// Whether `rx` matches at the start of `s` (anchors see the edges of `s`).
fn starts(rx: &Rx, s: &str) -> bool {
    rx.is_match_at_start(s)
}

/// Whether `rx` matches anywhere in `s` (anchors and lookbehinds see the edges of `s`).
fn within(rx: &Rx, s: &str) -> bool {
    rx.is_match_str(s)
}

/// How many characters of a string [`only_punct`] looks at first.
const PUNCT_HEAD: usize = 64;

/// Only punctuation and spaces.
pub(super) fn only_punct(s: &str) -> bool {
    // every start of such a string is one too: a long string that is not one fails on its start
    match s.char_indices().nth(PUNCT_HEAD) {
        Some((head, _)) if !starts(&ONLY_PUNCT, &s[..head]) => false,
        _ => starts(&ONLY_PUNCT, s),
    }
}

/// The tail of a JSON label / value pair: `"Date of birth", "value": `.
pub(super) fn json_pair(s: &str) -> bool {
    starts(&JSON_PAIR, s)
}

/// A sentence or clause end.
pub(super) fn sentence_end(s: &str) -> bool {
    within(&SENTENCE_END, s)
}

/// The gap between a cue and a date keeps them in one field: at most `limit` characters, no sentence end (a
/// question / clause break before a short answer is fine when `answer`) and no other field key (with `allow_keys`,
/// a JSON label / value pair or a value key is fine).
pub(super) fn gap_ok(gap: &str, limit: usize, allow_keys: bool, answer: bool) -> bool {
    if gap.chars().count() > limit {
        return false;
    }
    if only_punct(gap) || (allow_keys && json_pair(gap)) {
        return true;
    }
    if sentence_end(gap) && !(answer && starts(&ANSWER_BREAK, gap)) {
        return false;
    }
    !(within(&KEYISH, gap) && !(allow_keys && within(&VALUE_KEY, gap)))
}

/// A speaker prefix of a dialogue line ("Customer: ", "- A: ") and at most two short words.
pub(super) fn speaker(s: &str) -> bool {
    starts(&SPEAKER, s)
}

/// The cue at `a..b` is part of a quoted title ('Born to Run', „Narodený v Petržalke“), not a statement about a
/// person. A quoted string that is the cue itself is a field name, and one followed by `:` a JSON key.
pub(super) fn quoted(text: &Text, a: usize, b: usize) -> bool {
    let (ls, le) = text.line_bounds(a);
    let left = text.slice(ls.max(a.saturating_sub(30)), a);
    let right = text.slice(b, le.min(b + 30));
    let (open, close) = (OPEN_QUOTES.as_str(), CLOSE_QUOTES.as_str());
    let Some(i) = left.iter().rposition(|&c| open.contains(c)) else { return false };
    if left[i + 1..].iter().any(|&c| close.contains(c) && !open.contains(c)) {
        return false;
    }
    if left[i] == '\'' && i > 0 && is_alphabetic(left[i - 1]) {
        return false; // an apostrophe ("L'orfeó")
    }
    let Some(j) = right.iter().position(|&c| close.contains(c)) else { return false };
    let blank = |s: &[char]| s.iter().all(|&c| is_space(c));
    if blank(&left[i + 1..]) && blank(&right[..j]) {
        return false; // the quoted string is the cue itself: a field name ("født": "14. mars 1982")
    }
    let after: String = right[j + 1..].iter().collect();
    !starts(&JSON_AFTER, &after)
}

/// The cells of a table row: (start, end) offsets in `row` for `delim`.
fn cells(row: &str, delim: &str) -> Vec<(usize, usize)> {
    if delim == "  " {
        let t = Text::new(row);
        return FIXED_CELL.find_all(&t, 0, t.len()).iter().map(|m| (m.start, m.end)).collect();
    }
    let mut out = vec![];
    let mut pos = 0;
    for part in row.split(delim) {
        let n = part.chars().count();
        out.push((pos, pos + n));
        pos += n + 1;
    }
    out
}

/// The header row above has as many cells as `row` (fixed-width columns: about as many, and three at least).
fn header_fits(header: usize, row: usize, delim: &str) -> bool {
    if delim == "  " {
        header.abs_diff(row) <= 1 && header >= 3
    } else {
        header == row
    }
}

/// The column cells of the lines of a text, split once per line and delimiter, and which table columns have a
/// birth header: the dates of one row, and the rows under one header, share that work.
#[derive(Default)]
pub(super) struct Tables {
    lines: HashMap<usize, TableLine>,
    /// By (row start, delimiter, column).
    headed: HashMap<(usize, usize, usize), bool>,
}

/// One line, by [`DELIMITERS`] index.
#[derive(Default)]
struct TableLine {
    present: [Option<bool>; DELIMITERS.len()],
    cells: [Option<Vec<(usize, usize)>>; DELIMITERS.len()],
    blank: Option<bool>,
}

impl Tables {
    fn line(&mut self, start: usize) -> &mut TableLine {
        self.lines.entry(start).or_default()
    }

    /// Whether the line `start..end` holds the delimiter `d`.
    fn present(&mut self, text: &Text, (start, end): (usize, usize), d: usize) -> bool {
        *self.line(start).present[d].get_or_insert_with(|| {
            let row = text.sub(start, end);
            if DELIMITERS[d] == "  " {
                within(&WIDE_GAP, row)
            } else {
                row.contains(DELIMITERS[d])
            }
        })
    }

    /// The cells of the line `start..end` for the delimiter `d`.
    fn cells(&mut self, text: &Text, (start, end): (usize, usize), d: usize) -> &[(usize, usize)] {
        self.line(start).cells[d].get_or_insert_with(|| cells(text.sub(start, end), DELIMITERS[d]))
    }

    /// Whether the line `start..end` holds only white space.
    fn blank(&mut self, text: &Text, (start, end): (usize, usize)) -> bool {
        *self.line(start).blank.get_or_insert_with(|| text.sub(start, end).trim_matches(is_space).is_empty())
    }

    /// The date at `s` is in a delimited (`;`, tab, `|`, `,`) or fixed-width row whose column header, a line above
    /// in the same block, is a birth label, birth verb or birthday noun, or a birth abbreviation ("s.", "f.",
    /// "geb.").
    pub(super) fn table_header(&mut self, text: &Text, f: &Text, s: usize) -> bool {
        let row = text.line_bounds(s);
        if row.0 == 0 {
            return false; // no line above to hold a header
        }
        if KV_LINE.find_anchored(text, row.0, row.1).is_some() {
            return false; // a JSON / YAML "key": value line is no table row; its own key decides
        }
        let col = s - row.0;
        for d in 0..DELIMITERS.len() {
            if !self.present(text, row, d) {
                continue;
            }
            let row_cells = self.cells(text, row, d);
            let width = row_cells.len();
            // the cells are in order and do not overlap: the first that ends at or after `col` is the only one
            // that can hold it
            let k = row_cells.partition_point(|&(_, b)| b < col);
            if !row_cells.get(k).is_some_and(|&(a, _)| a <= col) {
                continue;
            }
            let headed = match self.headed.get(&(row.0, d, k)) {
                Some(&headed) => headed,
                None => {
                    let headed = self.header_above(text, f, row.0, d, (k, width));
                    self.headed.insert((row.0, d, k), headed);
                    headed
                }
            };
            if headed {
                return true;
            }
        }
        false
    }

    /// Column `k` of a row of `width` cells starting at `row_start` has a birth header in one of the
    /// [`HEADER_LINES`] lines above it, before a blank line.
    fn header_above(&mut self, text: &Text, f: &Text, row_start: usize, d: usize, (k, width): (usize, usize)) -> bool {
        let delim = DELIMITERS[d];
        let mut pos = row_start;
        let mut steps = 0;
        while pos > 0 && steps < HEADER_LINES {
            let (ps, pe) = text.line_bounds(pos - 1);
            pos = ps;
            steps += 1;
            if self.blank(text, (ps, pe)) {
                break;
            }
            let header = self.cells(text, (ps, pe), d);
            if !header_fits(header.len(), width, delim) || k >= header.len() {
                continue;
            }
            let (ca, cb) = (header[k].0 + ps, header[k].1 + ps);
            if KV_LINE.find_anchored(text, ps, pe).is_some() {
                continue; // a header cell is a name, not a "key": value pair
            }
            if HEADER_ABBR.find_exact(f, ca, cb).is_some()
                || [&*LABEL, &*BIRTHDAY, &*VERB].iter().any(|rx| rx.find(f, ca, cb + 1).is_some())
            {
                return true;
            }
        }
        false
    }
}

/// A dialogue answer: the date's line is (a speaker and) the date, and the turn before it holds one of `cues`
/// ("Date of birth?" / "Customer: 22-06-1975").
pub(super) fn dialogue_answer(text: &Text, s: usize, e: usize, cues: &[(usize, usize)]) -> bool {
    let (ls, le) = text.line_bounds(s);
    // the rest of the line first: it fails fast for every date but the last on a line
    if ls < 2 || !only_punct(text.sub(e, le)) || !speaker(text.sub(ls, s)) {
        return false;
    }
    let (mut ps, mut pe) = text.line_bounds(ls - 1);
    if text.sub(ps, pe).trim_matches(is_space).is_empty() {
        (ps, pe) = text.line_bounds(ps.saturating_sub(1));
    }
    cues.iter().any(|&(a, b)| ps <= a && b <= pe)
}
