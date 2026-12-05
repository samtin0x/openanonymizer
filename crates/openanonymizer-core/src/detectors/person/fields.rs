//! The labelled values of a text: `label: value` (also inside a line cut by `|`, `;`, tabs or `, `), a label on its
//! own line over its value or a list, `key=value`, `<tag>value</tag>`, the columns of an SQL `INSERT` and the cells of
//! delimited tables under their header.
use super::labels::words;
use super::vocab::{blank, collect, is_word_char, skip_ws};
use crate::text::Text;

/// How a value is attached to its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `label: value` on one line.
    Inline,
    /// A label alone on its line, the value on the next line (or a bulleted list under it).
    NextLine,
    /// `key=value` or `key => value`.
    Assign,
    /// `<tag>value</tag>`.
    Xml,
    /// A column of an SQL `INSERT ... VALUES`.
    Sql,
    /// A cell of a delimited table, under its header.
    Table,
}

/// A table row: the table's index in [`Fields::headers`] and the row's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Row {
    pub table: usize,
    pub line: usize,
}

/// One labelled value (code-point offsets into the text).
#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub label: String,
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    /// The index of the value's line.
    pub line: usize,
    /// The end of the value's line.
    pub line_end: usize,
    /// The end of the value's segment of the line (where the next field may start).
    pub seg_end: usize,
    pub row: Option<Row>,
}

/// The labelled values of a text and the headers of its tables.
#[derive(Debug, Default)]
pub(crate) struct Fields {
    pub items: Vec<Field>,
    pub headers: Vec<Vec<String>>,
}

/// The lines of a text as (start, end) code-point offsets, without the newline.
pub(crate) fn lines(ch: &[char]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut start = 0;
    for (i, &c) in ch.iter().enumerate() {
        if c == '\n' {
            out.push((start, i));
            start = i + 1;
        }
    }
    out.push((start, ch.len()));
    out
}

/// A `label: value` head: the label's span, whether the separator is `=` or `=>`, and where the value starts.
struct Head {
    label: (usize, usize),
    assign: bool,
    value: usize,
}

/// A character that ends a label: a separator, a quote, a bracket or a line end.
fn ends_label(c: char) -> bool {
    matches!(c, ':' | '：' | '=' | '\n' | '"' | '\'' | '`' | '{' | '}' | '[' | ']' | '|' | ';' | '<' | '>')
}
const QUOTES: &str = "\"'`";

/// The head of a field at the start of `a..b`.
fn head(ch: &[char], a: usize, b: usize) -> Option<Head> {
    let mut i = skip_ws(ch, a, b);
    while i < b && "-*•·>#".contains(ch[i]) {
        i += 1;
    }
    i = skip_ws(ch, i, b);
    while i < b && ch[i] == '*' {
        i += 1;
    }
    if i < b && QUOTES.contains(ch[i]) {
        i += 1;
    }
    let start = i;
    while i < b && !ends_label(ch[i]) {
        i += 1;
    }
    let mut end = i;
    while end > start && (ch[end - 1].is_whitespace() || ch[end - 1] == '*') {
        end -= 1;
    }
    if end == start || end - start > 48 || i >= b {
        return None;
    }
    if QUOTES.contains(ch[i]) {
        i += 1;
        while i < b && ch[i] == '*' {
            i += 1;
        }
        i = skip_ws(ch, i, b);
    }
    let assign = match ch.get(i) {
        Some(':' | '：') if i < b => {
            i += 1;
            false
        }
        Some('=') if i + 1 < b && ch[i + 1] == '>' => {
            i += 2;
            true
        }
        Some('=') if i < b && ch.get(i + 1) != Some(&'=') => {
            i += 1;
            true
        }
        _ => return None,
    };
    Some(Head { label: (start, end), assign, value: skip_ws(ch, i, b) })
}

/// Whether `a..b` can be a label: at most five words, and a letter.
fn label_ok(ch: &[char], (a, b): (usize, usize)) -> bool {
    let s = collect(&ch[a..b]);
    words(&s).count() <= 5 && s.chars().any(char::is_alphabetic)
}

/// The value inside `a..b` without surrounding spaces, quotes and asterisks.
fn strip_value(ch: &[char], mut a: usize, mut b: usize) -> Option<(usize, usize)> {
    let strip = |c: char| c.is_whitespace() || "\"'«»“”„*".contains(c);
    while a < b && strip(ch[a]) {
        a += 1;
    }
    while b > a && strip(ch[b - 1]) {
        b -= 1;
    }
    (b > a).then_some((a, b))
}

/// Where the segments of the line `a..b` end: at ` | `, `|`, `;`, a tab, ` – `, `, `, `{`, `[` and the CJK
/// separators. Returns (start, end) of each segment.
fn segments(ch: &[char], a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut last, mut i) = (a, a);
    while i < b {
        let c = ch[i];
        let spaced = c.is_whitespace()
            && i + 2 < b
            && matches!(ch[i + 1], '|' | '·' | '•' | '–' | '—')
            && ch[i + 2].is_whitespace();
        let len = if spaced {
            3
        } else if matches!(c, '|' | ';' | '\t' | '{' | '[' | '。' | '，' | '、' | '；') {
            1
        } else if c == ',' && i + 1 < b && ch[i + 1].is_whitespace() {
            skip_ws(ch, i + 1, b) - i
        } else {
            0
        };
        if len > 0 {
            out.push((last, i));
            i += len;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push((last, b));
    out
}

/// A URL query parameter: `?` or `&` in the word before `pos` on its line.
fn in_query(ch: &[char], line_start: usize, pos: usize) -> bool {
    ch[line_start..pos].iter().rev().take_while(|c| !c.is_whitespace()).any(|&c| c == '?' || c == '&')
}

struct Builder<'a> {
    ch: &'a [char],
    lines: Vec<(usize, usize)>,
    out: Fields,
}

impl Builder<'_> {
    fn push(&mut self, label: String, (start, end): (usize, usize), kind: Kind, line: usize, seg_end: usize) {
        let line_end = self.lines[line].1;
        self.out.items.push(Field { label, start, end, kind, line, line_end, seg_end, row: None });
    }

    fn text(&self, a: usize, b: usize) -> String {
        collect(&self.ch[a..b])
    }

    fn inline_fields(&mut self, li: usize) {
        let (ls, le) = self.lines[li];
        for (a, b) in segments(self.ch, ls, le) {
            let Some(h) = head(self.ch, a, b) else { continue };
            if !label_ok(self.ch, h.label) || (h.assign && in_query(self.ch, ls, h.label.0)) {
                continue;
            }
            let label = self.text(h.label.0, h.label.1);
            if let Some(v) = strip_value(self.ch, h.value, b) {
                let kind = if h.assign { Kind::Assign } else { Kind::Inline };
                self.push(label, v, kind, li, b);
            } else if blank(self.ch, b, le) {
                self.next_line_values(li, &label);
            }
        }
    }

    /// The value on the line after a label that ends its line, or the bulleted list under it.
    fn next_line_values(&mut self, li: usize, label: &str) {
        let ch = self.ch;
        let Some(&(ns, ne)) = self.lines.get(li + 1) else { return };
        if blank(ch, ns, ne) || head(ch, ns, ne).is_some() {
            return;
        }
        for k in li + 1..self.lines.len().min(li + 9) {
            let (s, e) = self.lines[k];
            if blank(ch, s, e) {
                break;
            }
            let bullet = bullet_end(ch, s, e);
            let st = bullet.unwrap_or_else(|| skip_ws(ch, s, e));
            if bullet.is_none() && head(ch, st, e).is_some() {
                break;
            }
            let mut end = e;
            while end > st && ch[end - 1].is_whitespace() {
                end -= 1;
            }
            if end > st {
                self.push(label.to_owned(), (st, end), Kind::NextLine, k, end);
            }
            if bullet.is_none() {
                break;
            }
        }
    }

    /// `key=value` without spaces around `=`, outside URLs.
    fn assignments(&mut self, li: usize) {
        let (ls, le) = self.lines[li];
        let ch = self.ch;
        for eq in (ls..le).filter(|&i| ch[i] == '=') {
            let Some(ks) = key_start(ch, ls, eq) else { continue };
            if (ks > ls && "?&".contains(ch[ks - 1])) || after_url(ch, ls, ks) {
                continue;
            }
            let Some((vs, ve)) = assigned_value(ch, eq + 1, le) else { continue };
            let label = self.text(ks, eq);
            self.push(label, (vs, ve), Kind::Assign, li, ve);
        }
    }

    /// `<tag ...>value</tag>` on one line.
    fn xml(&mut self, li: usize) {
        let (ls, le) = self.lines[li];
        let ch = self.ch;
        for open in (ls..le).filter(|&i| ch[i] == '<') {
            let ts = open + 1;
            let mut i = ts;
            if i >= le || !(ch[i].is_ascii_alphabetic() || ch[i] == '_') {
                continue;
            }
            while i < le && (ch[i].is_alphanumeric() || "_.-:".contains(ch[i])) {
                i += 1;
            }
            let te = i;
            if i < le && ch[i].is_whitespace() {
                while i < le && ch[i] != '>' {
                    i += 1;
                }
            }
            if i >= le || ch[i] != '>' {
                continue;
            }
            let vs = i + 1;
            let ve = (vs..le).find(|&k| ch[k] == '<').unwrap_or(le);
            let close: Vec<char> = "</".chars().chain(ch[ts..te].iter().copied()).chain(['>']).collect();
            if ve > vs && ve - vs <= 100 && ch[ve..].starts_with(&close) {
                let label = self.text(ts, te);
                self.push(label, (vs, ve), Kind::Xml, li, ve);
            }
        }
    }
}

/// The end of a bullet (`-`, `*`, `•`, `1.`, `2)`) and the spaces after it at the start of `s..e`.
fn bullet_end(ch: &[char], s: usize, e: usize) -> Option<usize> {
    let mut i = skip_ws(ch, s, e);
    if i < e && "-*•–—·".contains(ch[i]) {
        i += 1;
    } else {
        let d = (i..e.min(i + 2)).take_while(|&k| ch[k].is_ascii_digit()).count();
        if d == 0 || i + d >= e || !".)".contains(ch[i + d]) {
            return None;
        }
        i += d + 1;
    }
    let after = skip_ws(ch, i, e);
    (after > i).then_some(after)
}

/// The start of the key before the `=` at `eq`: a letter or `_` (or a character from U+00C0 on) and up to 40 word
/// characters, dots and hyphens, not preceded by a word character or a dot.
fn key_start(ch: &[char], ls: usize, eq: usize) -> Option<usize> {
    let mut s = eq;
    while s > ls && (is_word_char(ch[s - 1]) || ch[s - 1] == '.' || ch[s - 1] == '-') {
        s -= 1;
    }
    let first_ok = |c: char| c.is_ascii_alphabetic() || c == '_' || c >= '\u{c0}';
    let k = (s..eq).find(|&k| first_ok(ch[k]) && (k == ls || !(is_word_char(ch[k - 1]) || ch[k - 1] == '.')))?;
    (eq - k <= 41).then_some(k)
}

fn after_url(ch: &[char], ls: usize, ks: usize) -> bool {
    let before: String = ch[ls..ks].iter().collect();
    let word = before.rsplit(char::is_whitespace).next().unwrap_or("");
    word.contains("http://") || word.contains("https://")
}

/// The value after `key=`: a quoted string of up to 100 characters, or up to 100 characters other than spaces,
/// commas, semicolons and `&`.
fn assigned_value(ch: &[char], vs: usize, le: usize) -> Option<(usize, usize)> {
    if vs >= le {
        return None;
    }
    if ch[vs] == '"' || ch[vs] == '\'' {
        let q = ch[vs];
        if let Some(close) = (vs + 1..le.min(vs + 102)).find(|&k| ch[k] == q) {
            return (close > vs + 1).then_some((vs + 1, close));
        }
    }
    let end = (vs..le).find(|&k| ch[k].is_whitespace() || ",;&".contains(ch[k])).unwrap_or(le);
    let (a, b) = (vs, end.min(vs + 100));
    let a = if ch[a] == '"' || ch[a] == '\'' { a + 1 } else { a };
    let b = if b > a && (ch[b - 1] == '"' || ch[b - 1] == '\'') { b - 1 } else { b };
    (b > a).then_some((a, b))
}

/// The labelled values of `text`.
pub(crate) fn fields(text: &Text) -> Fields {
    let ch = text.chars();
    let mut b = Builder { ch, lines: lines(ch), out: Fields::default() };
    for li in 0..b.lines.len() {
        let (ls, le) = b.lines[li];
        if ls == le {
            continue;
        }
        if ch[ls..le].iter().any(|&c| matches!(c, ':' | '：' | '=')) {
            b.inline_fields(li);
        }
        if ch[ls..le].contains(&'=') {
            b.assignments(li);
        }
        if ch[ls..le].contains(&'<') {
            b.xml(li);
        }
    }
    super::tables::sql(&mut b.out, ch, &b.lines);
    super::tables::delimited(&mut b.out, ch, &b.lines);
    let mut seen = crate::matching::hash::FxSet::default();
    b.out.items.retain(|f| seen.insert((f.start, f.end, f.label.clone())));
    b.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str) -> Vec<(String, String, Kind)> {
        let t = Text::new(s);
        fields(&t).items.iter().map(|f| (f.label.clone(), t.sub(f.start, f.end).to_owned(), f.kind)).collect()
    }

    fn pair(l: &str, v: &str, k: Kind) -> (String, String, Kind) {
        (l.to_owned(), v.to_owned(), k)
    }

    #[test]
    fn inline_fields_and_segments() {
        assert_eq!(
            found("Name: Ana Ruiz | Age: 34; **City**: Lugo"),
            [
                pair("Name", "Ana Ruiz", Kind::Inline),
                pair("Age", "34", Kind::Inline),
                pair("City", "Lugo", Kind::Inline)
            ]
        );
        assert_eq!(found(r#""first_name": "Ana""#), [pair("first_name", "Ana", Kind::Inline)]);
        let query = found("see https://example.org/?name=ana");
        assert!(query.iter().all(|f| f.0 != "name"), "a query parameter");
    }

    #[test]
    fn next_line_values_and_lists() {
        assert_eq!(found("Patient:\nAna Ruiz\n"), [pair("Patient", "Ana Ruiz", Kind::NextLine)]);
        assert_eq!(
            found("Attendees:\n- Ana Ruiz\n- Bo Lind\n\nx"),
            [pair("Attendees", "Ana Ruiz", Kind::NextLine), pair("Attendees", "Bo Lind", Kind::NextLine)]
        );
    }

    #[test]
    fn assignments_and_xml() {
        let user = pair("user_name", "ana.r", Kind::Assign);
        assert_eq!(
            found("user_name=ana.r id=7"),
            [pair("user_name", "ana.r id=7", Kind::Assign), user, pair("id", "7", Kind::Assign)]
        );
        assert_eq!(found("<surname>Ruiz</surname>"), [pair("surname", "Ruiz", Kind::Xml)]);
    }
}
