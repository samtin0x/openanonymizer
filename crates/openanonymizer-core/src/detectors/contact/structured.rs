//! Usernames by position: a table column named like a username, a handle next to a person's name in brackets, a
//! chat speaker, a "Field: handle" line.
use super::labels::may_start_label;
use super::shape::{handle_shape, Shape};
use super::{add_username, domainish, Taken, HANDLE};
use crate::detectors::{Match, Reason};
use crate::matching::{Rx, RxMatch};
use crate::text::chars::is_space;
use crate::text::Text;
use std::sync::LazyLock;

/// A header cell that is a username label as a whole.
static COLUMN_LABEL: LazyLock<Rx> = crate::rule!("contact.col_label");
/// "Marta Przykład (`marta_przyklad`)".
static NAME_HANDLE: LazyLock<Rx> = crate::rule!("contact.name_handle");
/// "mire.test (Mirella Testa, ...)".
static HANDLE_NAME: LazyLock<Rx> = crate::rule!("contact.handle_name");
/// "[12:04] handle: ...", "09:12 handle joined", "[handle] ..." at the start of a line.
static SPEAKER: LazyLock<Rx> = crate::rule!("contact.speaker");
/// "handle wrote:" at the start of a line, on the folded text.
static WROTE: LazyLock<Rx> = crate::rule!("contact.wrote");
/// "Ilmoittaja: `oskari_testaaja`": a capitalised field name and a name-joined handle.
static KV_HANDLE: LazyLock<Rx> = crate::rule!("contact.kv_handle");

/// The cell delimiters of CSV, TSV and pipe tables, in the order a table is recognised by.
const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];
/// A header cell longer than this is not a column name.
const MAX_HEADER: usize = 30;

pub(super) fn find(text: &Text, folded: &Text, taken: &mut Taken, out: &mut Vec<Match>) {
    let s = text.as_str();
    if s.contains('\n') && s.contains(DELIMITERS) {
        table_columns(text, folded, taken, out);
    }
    if s.contains(" (") {
        for rx in [&*NAME_HANDLE, &*HANDLE_NAME] {
            for m in rx.find_all(text, 0, text.len()) {
                let Some((a, b)) = m.group(1) else { continue };
                if handle_shape(text.sub(a, b)) == Shape::Handle {
                    add_username(out, taken, text, a, b, Reason::Context);
                }
            }
        }
    }
    for m in line_handles(text, folded) {
        let Some((a, b)) = m.group(1) else { continue };
        let h = text.sub(a, b);
        if handle_shape(h) == Shape::Handle && !domainish(h) {
            add_username(out, taken, text, a, b, Reason::Context);
        }
    }
}

/// The chat speakers, "wrote:" lines and "Field: handle" lines, in that order. Each of these rules matches one line
/// from its start, and needs a colon (a speaker a colon or a bracket), so it is tried, anchored, at the start of each
/// line that has one.
fn line_handles(text: &Text, folded: &Text) -> Vec<RxMatch> {
    let ch = text.chars();
    let (mut speakers, mut wrote, mut fields) = (vec![], vec![], vec![]);
    let mut start = 0;
    while start <= ch.len() {
        let end = ch[start..].iter().position(|&c| c == '\n').map_or(ch.len(), |i| start + i);
        let line = &ch[start..end];
        let colon = line.contains(&':');
        if colon || line.contains(&'[') {
            speakers.extend(SPEAKER.find_anchored(text, start, text.len()));
        }
        if colon {
            wrote.extend(WROTE.find_anchored(folded, start, folded.len()));
            fields.extend(KV_HANDLE.find_anchored(text, start, text.len()));
        }
        start = end + 1;
    }
    speakers.extend(wrote);
    speakers.extend(fields);
    speakers
}

/// The handle-shaped cells of the columns a header row names.
fn table_columns(text: &Text, folded: &Text, taken: &mut Taken, out: &mut Vec<Match>) {
    let lines: Vec<&str> = text.as_str().split('\n').collect();
    let folded_lines: Vec<&str> = folded.as_str().split('\n').collect();
    let mut starts = Vec::with_capacity(lines.len());
    let mut pos = 0;
    for line in &lines {
        starts.push(pos);
        pos += line.chars().count() + 1;
    }
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let Some(d) = DELIMITERS.into_iter().find(|&d| line.contains(d)) else {
            i += 1;
            continue;
        };
        let columns: Vec<usize> = folded_lines[i]
            .split(d)
            .map(|header| header.trim_matches(is_space).trim_matches(['"', '\'', '#']).trim_matches(is_space))
            .enumerate()
            .filter(|(_, header)| !header.is_empty() && header.chars().count() <= MAX_HEADER && column_label(header))
            .map(|(k, _)| k)
            .collect();
        if columns.is_empty() {
            i += 1;
            continue;
        }
        let width = line.matches(d).count();
        let mut j = i + 1;
        while j < lines.len() && row_of(lines[j], d, width) {
            let mut off = starts[j];
            for (k, cell) in lines[j].split(d).enumerate() {
                if columns.contains(&k) {
                    let value = cell.trim_matches(is_space).trim_matches(['"', '\'']);
                    if !value.is_empty() && handle_shape(value) != Shape::None && HANDLE.is_full_match(value) {
                        let a = off + cell[..cell.find(value).unwrap_or(0)].chars().count();
                        add_username(out, taken, text, a, a + value.chars().count(), Reason::Structured);
                    }
                }
                off += cell.chars().count() + 1;
            }
            j += 1;
        }
        i = j;
    }
}

/// Whether a header cell is a username label as a whole (a column label starts like any label).
fn column_label(h: &str) -> bool {
    may_start_label(h.as_bytes(), 0) && COLUMN_LABEL.is_match_at_start(h)
}

/// Whether `line` is a row of a table of `width` delimiters: not blank, with as many delimiters or about as many.
fn row_of(line: &str, d: char, width: usize) -> bool {
    if line.trim_matches(is_space).is_empty() {
        return false;
    }
    let n = line.matches(d).count();
    n == width || n > 0 && n.abs_diff(width) <= width / 2
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn names(s: &str) -> Vec<String> {
        run(s).into_iter().filter(|(_, k)| *k == "USERNAME").map(|(v, _)| v).collect()
    }

    #[test]
    fn a_username_column() {
        let s = "name,login,city\nAnna Berg,anna_b,Oslo\nOlli Lahti,ollil,Turku\n\nlogin,x\nadmin,1";
        assert_eq!(names(s), ["anna_b", "ollil"]);
    }

    #[test]
    fn a_handle_next_to_a_name() {
        assert_eq!(names("Marta Przykład (marta_przyklad) wrote back"), ["marta_przyklad"]);
        assert_eq!(names("mire.test (Mirella Testa, Milano)"), ["mire.test"]);
    }

    #[test]
    fn chat_speakers_and_fields() {
        assert_eq!(names("[22:14] fatima_cav: hi all"), ["fatima_cav"]);
        assert_eq!(names("jan.kowal wrote:\n> quoted"), ["jan.kowal"]);
        assert_eq!(names("Ilmoittaja: oskari_testaaja"), ["oskari_testaaja"]);
        assert!(names("[10:02] anna.example.com: hi").is_empty(), "a host");
    }
}
