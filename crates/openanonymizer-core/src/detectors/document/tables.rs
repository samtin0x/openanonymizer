//! Tables whose header row names a document column ("jmeno;rp;platnost", "ime;vozniško;izdano"), then one value
//! per row. Header abbreviations (ŘP / VP for a driving licence, SPZ / EČV / RZ for a plate, DL) count only as whole
//! cells.
use super::plates::plate_at;
use super::{compact, doc_value_ok, DOC_SEPARATORS, DOC_VALUE, DRIVING, NOT_DOCUMENT, PASSPORT, PLATE_LABEL};
use crate::detectors::{DisjointSpans, Match, Reason, SpanIndex};
use crate::matching::Lexicon;
use crate::rules;
use crate::text::chars::{is_digit, is_space};
use crate::text::Text;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Whole-cell header abbreviations and the column type they name.
static CELL_ABBR: LazyLock<HashMap<String, String>> = LazyLock::new(|| rules::words("document.cell_abbr"));
/// The cell separators, in the order a table is recognised by.
const SEPARATORS: [char; 3] = [';', '\t', '|'];

pub(super) fn find(text: &Text, folded: &Text, found: &[Match], prior: &[Match]) -> Vec<Match> {
    let s = text.as_str();
    let mut out: Vec<Match> = vec![];
    let Some(sep) = SEPARATORS.into_iter().find(|&c| s.matches(c).count() >= 2) else { return out };
    let earlier = SpanIndex::new(found.iter().chain(prior).map(|m| (m.start, m.end)));
    let mut added = DisjointSpans::default();
    let mut pos = 0;
    // the header row in force: its number of cells and the type of each column
    let mut header: Option<(usize, Vec<Option<&'static str>>)> = None;
    for line in s.split('\n') {
        let start = pos;
        pos += line.chars().count() + 1;
        if !line.contains(sep) {
            header = None;
            continue;
        }
        let cells: Vec<&str> = line.split(sep).collect();
        let Some((_, columns)) = header.as_ref().filter(|(width, _)| *width == cells.len()) else {
            let kinds: Vec<Option<&'static str>> =
                cell_spans(start, &cells).map(|(a, b)| cell_kind(folded.sub(a, b))).collect();
            header = kinds.iter().any(Option::is_some).then_some((cells.len(), kinds));
            continue;
        };
        for ((a, b), kind) in cell_spans(start, &cells).zip(columns) {
            let Some(kind) = *kind else { continue };
            let cell = text.sub(a, b);
            let v = cell.trim_matches(is_space);
            let a = a + (cell.chars().count() - cell.trim_start_matches(is_space).chars().count());
            let b = a + v.chars().count();
            let ok = if kind == "LICENSE_PLATE" {
                plate_at(text, a, a + 1, true, None) == Some((a, b))
            } else {
                doc_value_ok(v) && DOC_VALUE.is_full_match(v)
            };
            if ok && !earlier.overlaps(a, b) && !added.overlaps(a, b) {
                added.insert(a, b);
                out.push(Match::new(a, b, kind, compact(v, &DOC_SEPARATORS), Reason::Context));
            }
        }
    }
    out
}

/// The code-point span of each cell of a line that starts at `start`.
fn cell_spans<'c>(start: usize, cells: &'c [&str]) -> impl Iterator<Item = (usize, usize)> + 'c {
    let mut off = start;
    cells.iter().map(move |c| {
        let a = off;
        off += c.chars().count() + 1;
        (a, a + c.chars().count())
    })
}

/// The column a header cell names, if any.
fn cell_kind(cell: &str) -> Option<&'static str> {
    let c = cell.trim_matches(is_space).trim_matches(['"', '\'']).trim_matches(is_space);
    if c.is_empty() || c.chars().any(is_digit) || c.chars().count() > 40 {
        return None;
    }
    if let Some(kind) = CELL_ABBR.get(c) {
        return Some(if kind == "LICENSE_PLATE" { "LICENSE_PLATE" } else { "DRIVER_LICENSE" });
    }
    let t = Text::new(c);
    let lexicons: [(&Lexicon, &'static str); 3] =
        [(&DRIVING, "DRIVER_LICENSE"), (&PASSPORT, "PASSPORT"), (&PLATE_LABEL, "LICENSE_PLATE")];
    for (lexicon, kind) in lexicons {
        if let Some(m) = lexicon.find(&t, 0, t.len()) {
            if m.end - m.start >= 3 && !NOT_DOCUMENT.is_match_in(&t, 0, t.len()) {
                return Some(kind);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;
    use super::*;

    #[test]
    fn a_column_named_by_its_header() {
        let s = "jmeno;rp;platnost\nJana;EB 482913;2031\nPetr;EC 771204;2029";
        assert_eq!(run(s), [("DRIVER_LICENSE", "EB482913".to_owned()), ("DRIVER_LICENSE", "EC771204".to_owned())]);
        let s = "name|spz|color\nJana|1A2 3456|red\nPetr|ABC|blue";
        assert_eq!(run(s), [("LICENSE_PLATE", "1A23456".to_owned())]);
    }

    #[test]
    fn header_cells() {
        assert_eq!(cell_kind(" \"passport\" "), Some("PASSPORT"));
        assert_eq!(cell_kind("dl no"), Some("DRIVER_LICENSE"));
        assert_eq!(cell_kind("software license"), None);
        assert_eq!(cell_kind("col2"), None, "a digit");
    }

    #[test]
    fn a_header_holds_only_for_rows_of_its_width() {
        assert!(run("x;passport\nJana;X4827135;extra\nPetr;X4827136").iter().all(|(_, v)| v != "X4827135"));
    }
}
