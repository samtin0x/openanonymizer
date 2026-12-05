//! Table cells: a value in a column whose header is a cue.

use crate::cues::{Cue, Cues};
use crate::detectors::identity::LazyRx;
use crate::rule;
use crate::text::chars::is_digit;
use crate::text::Text;

static MD_RULE: LazyRx = rule!("contextual.md_rule");

fn split_cells(text: &Text, s: usize, e: usize, d: char) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut x = s;
    for k in s..=e {
        if k == e || text.ch(k) == d {
            out.push((x, k));
            x = k + 1;
        }
    }
    out
}

pub(crate) fn table_cells(text: &Text, cues: &Cues) -> Vec<(usize, usize, Cue)> {
    if !text.chars().contains(&'\n') {
        return vec![];
    }
    let mut lines = vec![];
    let mut pos = 0;
    for ln in text.as_str().split('\n') {
        let l = ln.chars().count();
        lines.push((pos, pos + l));
        pos += l + 1;
    }
    let mut out = vec![];
    let mut header_line = 0;
    while header_line + 1 < lines.len() {
        let (line_start, line_end) = lines[header_line];
        let line = text.sub(line_start, line_end);
        let Some(delimiter) = [';', '\t', '|', ','].into_iter().find(|&c| line.contains(c)) else {
            header_line += 1;
            continue;
        };
        let cells = split_cells(text, line_start, line_end, delimiter);
        let mut heads: Vec<(usize, Cue)> = vec![];
        for (column, &(cell_start, cell_end)) in cells.iter().enumerate() {
            if cell_end - cell_start <= 48 && !text.slice(cell_start, cell_end).iter().any(|&c| is_digit(c)) {
                let hit: Vec<&Cue> =
                    cues.items.iter().filter(|it| cell_start <= it.start && it.end <= cell_end).collect();
                if let Some(header) = hit.last() {
                    heads.push((column, (*header).clone()));
                }
            }
        }
        if heads.is_empty() {
            header_line += 1;
            continue;
        }
        let mut row_line = header_line + 1;
        while row_line < lines.len() {
            let (rs, re_) = lines[row_line];
            if delimiter == '|' && MD_RULE.find_exact(text, rs, re_).is_some() {
                row_line += 1;
                continue;
            }
            let row = split_cells(text, rs, re_, delimiter);
            if row.len() != cells.len() {
                break;
            }
            for (column, cue) in &heads {
                out.push((row[*column].0, row[*column].1, cue.clone()));
            }
            row_line += 1;
        }
        header_line = row_line;
    }
    out
}
