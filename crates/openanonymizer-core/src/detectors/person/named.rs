//! Names in labelled fields: a name label (name, first name, signed by, attendees...) or a role label (patient,
//! tenant, driver...) followed by a name-shaped value, and the fields that announce a quasi-identifier or a special
//! category.
//!
//! A bare "name" label may also name a thing, so a one-word value under it waits for evidence that the text is
//! about a person, and a record whose other keys describe a thing (price, category, capacity) takes none. A
//! one-word value of a role, workflow or correspondent label waits as well ("Reporter: Monitoring", "From:
//! Calendar").
use super::fields::{Field, Fields, Kind, Row};
use super::labels::{about_statistics, about_thing, bare_name, words, Label, Mask, LABELS, MASKS};
use super::shape::{after_lead_in, ends_field, list_continuation, name_prefix, word_count};
use super::speakers::dialogue_labels;
use super::veto::not_a_name;
use super::vocab::{fold_word, is_unspaced, uncased, VOCAB};
use super::{Name, Source};
use crate::matching::hash::FxSet;
use crate::text::Text;

/// What the labelled fields of a text hold.
#[derive(Debug, Default)]
pub(crate) struct Labelled {
    pub names: Vec<Name>,
    /// Names that count only when the text is about a person.
    pub pending: Vec<Name>,
    /// The fields labelled with a quasi-identifier or special-category family: (field index, family bit).
    pub categories: Vec<(usize, Mask)>,
}

struct Context<'a> {
    text: &'a Text,
    fields: &'a Fields,
    labels: Vec<Label>,
    masks: Vec<Mask>,
    email_header: bool,
    dialogue: FxSet<String>,
}

/// Whether the labels make an e-mail header: two correspondent labels, or one with a subject or date.
fn email_header(labels: &[Label], masks: &[Mask]) -> bool {
    let corr = MASKS.correspondence;
    let mut seen: FxSet<String> = FxSet::default();
    for (l, m) in labels.iter().zip(masks) {
        if m & corr != 0 {
            seen.insert(l.joined());
        }
    }
    seen.len() >= 2 || (!seen.is_empty() && labels.iter().any(|l| VOCAB.header_labels.has(&l.joined())))
}

/// Whether a name or role label opens two free fields or more: only then can it be a transcript's speaker.
fn repeated_name_label(fields: &Fields, labels: &[Label], masks: &[Mask], fams: Mask) -> bool {
    let mut seen: FxSet<&str> = FxSet::default();
    fields.items.iter().zip(labels.iter().zip(masks)).any(|(f, (l, m))| {
        matches!(f.kind, Kind::Inline | Kind::NextLine) && m & fams != 0 && !seen.insert(l.folded.as_str())
    })
}

/// The labelled names and category fields of `text`.
pub(crate) fn labelled(text: &Text, fields: &Fields) -> Labelled {
    let labels: Vec<Label> = fields.items.iter().map(|f| Label::new(&f.label)).collect();
    let masks: Vec<Mask> = labels.iter().map(|l| LABELS.matching(l)).collect();
    let email_header = email_header(&labels, &masks);
    let (name, role) = (MASKS.name, MASKS.role);
    let named_free = repeated_name_label(fields, &labels, &masks, name | role);
    let dialogue = if named_free { dialogue_labels(text) } else { FxSet::default() };
    let cx = Context { text, fields, labels, masks, email_header, dialogue };
    let mut out = Labelled::default();
    for (i, f) in fields.items.iter().enumerate() {
        let l = &cx.labels[i];
        let fams = LABELS.headed(l, cx.masks[i] & (name | role));
        if fams != 0 && cx.is_turn(f, l) {
            continue;
        }
        if fams != 0 && !about_thing(l) {
            cx.name_field(i, fams, &mut out);
            continue;
        }
        if f.kind != Kind::Assign && !about_statistics(l) {
            let cats = MASKS.quasi | MASKS.special;
            let fams = LABELS.headed(l, cx.masks[i] & cats);
            if fams != 0 {
                out.categories.push((i, fams & fams.wrapping_neg()));
            }
        }
    }
    drop_specimen_pairs(text, &mut out);
    out
}

/// Drops a first and a last name of two neighbouring fields that together make a specimen name ("Nome: Mario",
/// "Cognome: Rossi").
fn drop_specimen_pairs(text: &Text, out: &mut Labelled) {
    let mut all: Vec<(usize, usize)> = out.names.iter().chain(&out.pending).map(|n| (n.start, n.end)).collect();
    all.sort_unstable();
    let mut specimen: FxSet<(usize, usize)> = FxSet::default();
    for w in all.windows(2) {
        let near = text.sub(w[0].1, w[1].0).chars().filter(|&c| c == '\n').count() <= 1;
        if near && super::veto::specimen_pair(text.sub(w[0].0, w[0].1), text.sub(w[1].0, w[1].1)) {
            specimen.extend([w[0], w[1]]);
        }
    }
    if !specimen.is_empty() {
        out.names.retain(|n| !specimen.contains(&(n.start, n.end)));
        out.pending.retain(|n| !specimen.contains(&(n.start, n.end)));
    }
}

impl Context<'_> {
    /// A speaker turn of a transcript ("Client: Fine, thanks."), not a form field.
    fn is_turn(&self, f: &Field, l: &Label) -> bool {
        if !matches!(f.kind, Kind::Inline | Kind::NextLine) || !self.dialogue.contains(l.folded.trim()) {
            return false;
        }
        let ch = self.text.chars();
        let v = self.text.sub(f.start, f.end);
        let first = words(v).next().unwrap_or("");
        let short = name_prefix(ch, f.start, f.end)
            .is_none_or(|(a, b)| word_count(ch, a, b) < 2 && !ch[a..b].iter().any(|&c| is_unspaced(c)));
        let fw = fold_word(first);
        short
            || uncased(first)
            || v.trim().chars().next().is_some_and(is_unspaced)
            || VOCAB.greetings.has(&fw)
            || VOCAB.greeting_times.has(&fw)
    }

    /// Whether the field's families let it take a name at all.
    fn takes_name(&self, i: usize, fams: Mask) -> bool {
        let f = &self.fields.items[i];
        if fams == MASKS.correspondence && !self.email_header && word_count(self.text.chars(), f.start, f.end) < 2 {
            return false;
        }
        if f.kind == Kind::Assign {
            let key = &self.labels[i];
            return VOCAB.name_keys.iter().any(|k| key.folded.contains(k.as_str())) && !bare_name(key);
        }
        true
    }

    fn name_field(&self, index: usize, fams: Mask, out: &mut Labelled) {
        if !self.takes_name(index, fams) {
            return;
        }
        let ch = self.text.chars();
        let field = &self.fields.items[index];
        let free = matches!(field.kind, Kind::Inline | Kind::NextLine);
        let Some((start, end)) = name_prefix(ch, field.start, field.end)
            .or_else(|| free.then(|| after_lead_in(ch, field.start, field.end)).flatten())
        else {
            return;
        };
        let rest_end = if free { field.seg_end } else { field.end };
        let rest = &ch[end..rest_end.max(end)];
        let bare = bare_name(&self.labels[index]);
        let after_end = if free { field.line_end } else { field.end };
        if !ends_field(rest)
            || rest.first() == Some(&'(')
            || not_a_name(ch, start, end, after_end)
            || (bare && self.record_of_thing(field))
        {
            return;
        }
        if field.kind == Kind::Table
            && bare
            && !field.row.is_some_and(|r| header_has_person(&self.fields.headers[r.table]))
        {
            return;
        }
        let one_word = word_count(ch, start, end) < 2 && !ch[start..end].iter().any(|&c| is_unspaced(c));
        let name = Name { start, end, source: Source::Field, row: field.row };
        if one_word && ((bare && field.kind != Kind::Table) || role_only(fams)) {
            out.pending.push(name);
            return;
        }
        out.names.push(name);
        if free {
            for (start, end) in list_continuation(ch, end, field.line_end) {
                out.names.push(Name { start, end, source: Source::Field, row: None });
            }
        }
    }

    /// A bare name field in a record about a thing: a field within three lines has a thing key (price, category,
    /// capacity, breed...).
    fn record_of_thing(&self, f: &Field) -> bool {
        let lo = f.line.saturating_sub(3);
        self.fields
            .items
            .iter()
            .zip(&self.labels)
            .filter(|(g, _)| g.line >= lo && g.line <= f.line + 3)
            .any(|(_, l)| l.words.iter().any(|w| VOCAB.thing_keys.has(w)))
    }
}

/// Whether a one-word value of the label waits for an anchor: the label is a role, a workflow actor or a
/// correspondent ("Reporter: Monitoring", "From: Calendar"), not a name, signature, contact or attendance label.
fn role_only(fams: Mask) -> bool {
    fams & MASKS.strong == 0
}

/// Whether a table header names a person column: a role, a quasi-identifier, a contact person or a qualified name,
/// or a contact or birth column (e-mail, phone, date of birth, surname).
pub(crate) fn header_has_person(header: &[String]) -> bool {
    let (person, name_field) = (MASKS.person_columns, MASKS.name_field);
    header.iter().any(|h| {
        let l = Label::new(h);
        let fams = LABELS.matching(&l) & person;
        let named = fams != 0 && !about_statistics(&l) && !about_thing(&l) && !(fams == name_field && bare_name(&l));
        named || VOCAB.person_columns.iter().any(|c| l.folded.contains(c.as_str()))
    })
}

/// The rows of `names`.
pub(crate) fn rows(names: &[Name]) -> FxSet<Row> {
    names.iter().filter_map(|n| n.row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::person::fields::fields;

    fn found(s: &str) -> (Vec<String>, Vec<String>) {
        let t = Text::new(s);
        let l = labelled(&t, &fields(&t));
        let txt = |v: &[Name]| v.iter().map(|n| t.sub(n.start, n.end).to_owned()).collect();
        (txt(&l.names), txt(&l.pending))
    }

    #[test]
    fn name_and_role_fields() {
        assert_eq!(found("Vorname: Jürgen\nNachname: Weiß").0, ["Jürgen", "Weiß"]);
        assert_eq!(found("Patient: Tomasz Wiśniewski, 63").0, ["Tomasz Wiśniewski"]);
        assert_eq!(found("Witnesses: Anna Berg, Jo Lind and Ola Moe").0, ["Anna Berg", "Jo Lind", "Ola Moe"]);
        assert_eq!(found("Name: Ana").1, ["Ana"], "a bare name of one word waits for an anchor");
    }

    #[test]
    fn things_and_code_are_not_names() {
        assert!(found("Portal name: MyChart").0.is_empty());
        assert!(found("Nome prodotto: Gioconda\nNome: Bella Vista\nCategoria: Ristorante").0.is_empty());
        assert!(found("name = \"Tokyo\"\nclient = Client(name=\"Default Pool\")").0.is_empty());
        assert!(found("Reporter: Monitoring").0.is_empty());
    }
}
