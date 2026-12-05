//! Labelled values in rows: the columns of an SQL `INSERT ... VALUES` line, and the cells of tables delimited by
//! `|`, tabs, `;` or `,` under their header line.
use super::fields::{Field, Fields, Kind, Row};

fn trim(ch: &[char], mut a: usize, mut b: usize, also: &str) -> (usize, usize) {
    while a < b && (ch[a].is_whitespace() || also.contains(ch[a])) {
        a += 1;
    }
    while b > a && (ch[b - 1].is_whitespace() || also.contains(ch[b - 1])) {
        b -= 1;
    }
    (a, b)
}

fn text(ch: &[char], (a, b): (usize, usize)) -> String {
    ch[a..b].iter().collect()
}

/// `(a, b, c) VALUES (x, 'y', z)`: the parenthesised column list and the values, as spans.
fn insert_parts(ch: &[char], ls: usize, le: usize) -> Option<((usize, usize), (usize, usize))> {
    let lc: Vec<char> = ch[ls..le].iter().map(char::to_ascii_lowercase).collect();
    let at = (0..lc.len().saturating_sub(5)).find(|&i| lc[i..].starts_with(&['v', 'a', 'l', 'u', 'e', 's']))?;
    let (kw, kw_end) = (ls + at, ls + at + 6);
    let close = (ls..kw).rev().find(|&i| !ch[i].is_whitespace()).filter(|&i| ch[i] == ')')?;
    let open = (ls..close).rev().find(|&i| ch[i] == '(' || ch[i] == ')').filter(|&i| ch[i] == '(')?;
    let vopen = (kw_end..le).find(|&i| !ch[i].is_whitespace()).filter(|&i| ch[i] == '(')?;
    let vclose = (vopen + 1..le).rev().find(|&i| ch[i] == ')')?;
    Some(((open + 1, close), (vopen + 1, vclose)))
}

/// The columns of an SQL `INSERT` on each line, labelled with their column names.
pub(super) fn sql(out: &mut Fields, ch: &[char], lines: &[(usize, usize)]) {
    for (li, &(ls, le)) in lines.iter().enumerate() {
        if !ch[ls..le].iter().any(|c| *c == 'v' || *c == 'V') || !ch[ls..le].contains(&'(') {
            continue;
        }
        let Some((cols, vals)) = insert_parts(ch, ls, le) else { continue };
        let names: Vec<String> =
            split(ch, cols.0, cols.1, ',').into_iter().map(|(a, b)| text(ch, trim(ch, a, b, "`\"[]"))).collect();
        let table = out.headers.len();
        let mut i = vals.0;
        let mut col = 0;
        while i < vals.1 && col < names.len() {
            if ch[i] == ',' || ch[i].is_whitespace() {
                i += 1;
                continue;
            }
            let (a, b, next) = if ch[i] == '\'' {
                let close = (i + 1..vals.1).find(|&k| ch[k] == '\'').unwrap_or(vals.1);
                (i + 1, close, close + 1)
            } else {
                let end = (i..vals.1).find(|&k| ch[k] == ',').unwrap_or(vals.1);
                (i, end, end)
            };
            if ch[a..b].iter().any(|c| !c.is_whitespace()) {
                let row = Some(Row { table, line: li });
                let label = names[col].clone();
                out.items.push(Field {
                    label,
                    start: a,
                    end: b,
                    kind: Kind::Sql,
                    line: li,
                    line_end: le,
                    seg_end: b,
                    row,
                });
            }
            col += 1;
            i = next;
        }
        out.headers.push(names);
    }
}

fn split(ch: &[char], a: usize, b: usize, d: char) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut s = a;
    for (i, &c) in ch.iter().enumerate().take(b).skip(a) {
        if c == d {
            out.push((s, i));
            s = i + 1;
        }
    }
    out.push((s, b));
    out
}

fn count(ch: &[char], (a, b): (usize, usize), d: char) -> usize {
    ch[a..b].iter().filter(|&&c| c == d).count()
}

/// A Markdown table rule: `|---|:--:|`.
fn rule_line(ch: &[char], (a, b): (usize, usize)) -> bool {
    let (a, b) = trim(ch, a, b, "");
    let (a, b) = (a + usize::from(a < b && ch[a] == '|'), b - usize::from(b > a && ch[b - 1] == '|'));
    b > a && ch[a..b].iter().all(|&c| c.is_whitespace() || ":|-".contains(c))
}

/// The header cells of a table, or None when a cell is empty, longer than 40 characters or holds 3 digits in a row.
fn header(ch: &[char], line: (usize, usize), d: char) -> Option<Vec<String>> {
    let (a, b) = if d == '|' { trim(ch, line.0, line.1, "|") } else { line };
    let cells: Vec<String> = split(ch, a, b, d).into_iter().map(|(s, e)| text(ch, trim(ch, s, e, "\"'*"))).collect();
    let ok = |h: &String| {
        let n = h.chars().count();
        let mut run = 0;
        let digits = h.chars().any(|c| {
            run = if c.is_ascii_digit() { run + 1 } else { 0 };
            run >= 3
        });
        n > 0 && n <= 40 && !digits
    };
    cells.iter().all(ok).then_some(cells)
}

/// The cells of the tables delimited by `|`, tabs, `;` or `,` (two or more commas), under their header line.
pub(super) fn delimited(out: &mut Fields, ch: &[char], lines: &[(usize, usize)]) {
    for d in ['|', '\t', ';', ','] {
        let mut li = 0;
        while li < lines.len() {
            let n = count(ch, lines[li], d);
            if n < 1 || (d == ',' && n < 2) {
                li += 1;
                continue;
            }
            let mut j = li;
            while j + 1 < lines.len() && (count(ch, lines[j + 1], d) == n || (d == '|' && rule_line(ch, lines[j + 1])))
            {
                j += 1;
            }
            if j > li {
                if let Some(h) = header(ch, lines[li], d) {
                    rows(out, ch, lines, (li, j), d, h);
                }
            }
            li = j + 1;
        }
    }
}

fn rows(
    out: &mut Fields,
    ch: &[char],
    lines: &[(usize, usize)],
    (head, last): (usize, usize),
    d: char,
    h: Vec<String>,
) {
    let table = out.headers.len();
    for (line, &(ls, le)) in lines.iter().enumerate().take(last + 1).skip(head + 1) {
        if d == '|' && rule_line(ch, (ls, le)) {
            continue;
        }
        let (mut from, mut to) = (ls, le);
        let lead = (ls..le).find(|&i| !ch[i].is_whitespace());
        if d == '|' && lead.is_some_and(|i| ch[i] == '|') {
            from = lead.unwrap_or(ls) + 1;
            while to > from && (ch[to - 1].is_whitespace() || ch[to - 1] == '|') {
                to -= 1;
            }
        }
        for (ci, cell) in split(ch, from, to, d).into_iter().enumerate() {
            let (start, end) = trim(ch, cell.0, cell.1, "\"'");
            if end > start && ci < h.len() {
                let row = Some(Row { table, line });
                let label = h[ci].clone();
                out.items.push(Field { label, start, end, kind: Kind::Table, line, line_end: le, seg_end: end, row });
            }
        }
    }
    out.headers.push(h);
}

#[cfg(test)]
mod tests {
    use crate::detectors::person::fields::{fields, Kind};
    use crate::text::Text;

    fn cells(s: &str) -> Vec<(String, String)> {
        let t = Text::new(s);
        let f = fields(&t);
        f.items
            .iter()
            .filter(|x| matches!(x.kind, Kind::Table | Kind::Sql))
            .map(|x| (x.label.clone(), t.sub(x.start, x.end).to_owned()))
            .collect()
    }

    #[test]
    fn table_cells_take_their_header() {
        let got = cells("| Name | Age |\n|---|---|\n| Ana Ruiz | 34 |");
        assert_eq!(got, [("Name".to_owned(), "Ana Ruiz".to_owned()), ("Age".to_owned(), "34".to_owned())]);
        let csv = cells("first_name,last_name,city\nAna,Ruiz,Lugo");
        assert_eq!(csv.len(), 3);
        assert_eq!(csv[1], ("last_name".to_owned(), "Ruiz".to_owned()));
    }

    #[test]
    fn sql_columns() {
        let got = cells("INSERT INTO p (name, age) VALUES ('Ana Ruiz', 34);");
        assert_eq!(got, [("name".to_owned(), "Ana Ruiz".to_owned()), ("age".to_owned(), "34".to_owned())]);
    }
}
