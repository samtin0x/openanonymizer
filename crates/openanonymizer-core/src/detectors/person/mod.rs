//! PERSON: people's names, from rules only, where the text's own conventions say a name stands.
//!
//! - Labelled fields: a name label (name, first name, signed by, attendees...) or a role label (patient, tenant,
//!   driver...) followed by a name-shaped value, in `label: value` lines, under a label line, in `key=value`, XML,
//!   SQL `INSERT` columns and table cells (`named`, `fields`).
//! - Letters: after a greeting, after or under a closing, under a `--` line, and alone at the end of a letter
//!   (`letters`).
//! - Speakers of a timestamped chat or of a transcript whose named speakers alternate in sentences, and the author
//!   of a quoted e-mail (`speakers`).
//! - Running text: a given name of the built-in list before a surname, a title before a name, and a given name
//!   alone in a person context (`prose`, lists in `rules/names.toml`).
//! - E-mail display names (`"Sarah Jones" <sarah@acme.com>`).
//!
//! A name ends at a digit, at the next label, or at the end of the line or field (`shape`). Organisations, teams,
//! departments, domains, placeholders and role words alone are vetoed (`veto`). A title just before a name joins
//! its span. A name found once is masked wherever the same whole name occurs again, and so is each of its given and
//! family names alone, and the name parts of e-mail local parts and handles (`propagate`).
//!
//! The same analysis tells the QUASI and SPECIAL finders whether a text is about a person. The word lists are in
//! `rules/person.toml`.
mod fields;
mod labels;
mod letters;
mod named;
mod propagate;
mod prose;
mod shape;
mod speakers;
mod tables;
mod veto;
pub(crate) mod vocab;

use crate::cues::Cues;
use crate::detectors::{Detector, Match, Reason, SpanIndex};
use crate::text::Text;
pub(crate) use fields::{Field, Fields, Kind, Row};
pub(crate) use labels::{words, Group, Label, Mask, LABELS, MASKS};
pub(crate) use named::{header_has_person, rows};
pub(crate) use veto::placeholder_value;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use veto::{legal_form, rejected};
use vocab::{fold_word, is_han, is_word_char, uncased, VOCAB};

/// The entity type of a person's name.
pub const PERSON: &str = "PERSON";

/// The context a name was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// A labelled field.
    Field,
    /// A letter convention: greeting, closing, signature.
    Letter,
    /// A chat or transcript speaker, or a quoted author.
    Speaker,
    /// Running text: a given name with a surname, a title or a person context.
    Prose,
}

/// A name found in its context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub start: usize,
    pub end: usize,
    pub source: Source,
    /// The table or `INSERT` row of a name found in a cell.
    pub row: Option<Row>,
}

/// The person analysis of a text, shared by the PERSON, QUASI and SPECIAL finders (computed once per text, on the
/// first use, whichever finders are on).
#[derive(Debug, Default)]
pub(crate) struct Analysis {
    pub fields: Fields,
    labelled: named::Labelled,
    others: Vec<Name>,
    /// An age, gender or nationality field with a value: the record describes someone.
    intrinsic: bool,
    /// The words of the text.
    words: prose::TextWords,
}

impl Analysis {
    /// The analysis of `text`, kept in its cues.
    pub(crate) fn of<'c>(text: &Text, cues: &'c Cues) -> &'c Analysis {
        cues.people.get_or_init(|| Analysis::new(text))
    }

    fn new(text: &Text) -> Analysis {
        let fields = fields::fields(text);
        let labelled = named::labelled(text, &fields);
        let source = |source| move |(start, end)| Name { start, end, source, row: None };
        let mut others: Vec<Name> = letters::letter_names(text).into_iter().map(source(Source::Letter)).collect();
        others.extend(speakers::speaker_names(text).into_iter().map(source(Source::Speaker)));
        let words = prose::TextWords::of(text.chars());
        // a name in the value of a role field waiting for a person ("Architect: Henry Bacon") is that field's to
        // decide
        let pending = SpanIndex::new(labelled.pending.iter().map(|n| (n.start, n.end)));
        let prose = prose::prose_names(text, &words).into_iter().filter(|&(a, b)| !pending.overlaps(a, b));
        others.extend(prose.map(source(Source::Prose)));
        let intrinsic = labelled.categories.iter().any(|&(i, bit)| {
            let key = LABELS.family(bit.trailing_zeros()).key.as_str();
            ["age", "gender", "nationality"].contains(&key)
                && crate::detectors::quasi::value(text, &fields.items[i], key).is_some()
        });
        Analysis { fields, labelled, others, intrinsic, words }
    }

    /// The names of the text: those found on their own, and the waiting ones when the text is about a person (a
    /// name found on its own, a personal identifier in `taken`, or an age, gender or nationality field).
    pub(crate) fn names(&self, taken: &[Match]) -> Vec<Name> {
        let mut v: Vec<Name> = self.labelled.names.iter().chain(&self.others).copied().collect();
        if !self.labelled.pending.is_empty() && (!v.is_empty() || self.intrinsic || personal_id(taken)) {
            v.extend(&self.labelled.pending);
        }
        v
    }

    /// The fields labelled with a quasi-identifier or special-category family: (field, family bit).
    pub(crate) fn categories(&self) -> impl Iterator<Item = (&Field, Mask)> {
        self.labelled.categories.iter().map(|&(i, bit)| (&self.fields.items[i], bit))
    }

    /// Whether a quasi-identifier or special-category field counts: the text names a person (`anchored`: a name, or
    /// a personal identifier), and a table cell's row holds a name or its header a person column.
    pub(crate) fn admits(&self, f: &Field, names: &[Name], anchored: bool) -> bool {
        match (f.kind, f.row) {
            (Kind::Table, Some(r)) => {
                rows(names).contains(&r) || (anchored && header_has_person(&self.fields.headers[r.table]))
            }
            _ => anchored,
        }
    }
}

/// Whether `taken` holds a personal identifier (a date of birth, a national ID, a passport...).
pub(crate) fn personal_id(taken: &[Match]) -> bool {
    taken.iter().any(|m| VOCAB.personal_ids.contains(&m.kind))
}

/// `start` moved back over up to two titles just before it (`Dr.`, `MUDr.`, `д-р`).
pub(crate) fn with_titles(ch: &[char], mut start: usize) -> usize {
    for _ in 0..2 {
        let ws = ch[..start].iter().rev().take_while(|c| c.is_whitespace()).count();
        if ws == 0 || ws == start {
            break;
        }
        let end = start - ws;
        let run = ch[..end].iter().rev().take_while(|c| !c.is_whitespace()).count();
        let mut s = end - run;
        while s < end && "([\"'“«:：,".contains(ch[s]) {
            s += 1;
        }
        let token: String = ch[s..end].iter().collect();
        if s == end || end - s > 12 || !VOCAB.honorifics.has(&fold_word(&token)) {
            break;
        }
        start = s;
    }
    start
}

/// Whether a found name may be looked for elsewhere: a name of several words, or one word of three characters or
/// more (two in Han) that is no label, role, greeting or particle word.
pub(crate) fn repeatable(name: &str) -> bool {
    if name.split_whitespace().count() > 1 {
        return true;
    }
    let f = fold_word(name);
    let v = &*VOCAB;
    name.chars().count() >= if name.chars().any(is_han) { 2 } else { 3 }
        && !labels::label_word(&f)
        && !v.speaker_roles.has(&f)
        && !v.greetings.has(&f)
        && !v.particles.has(&f)
        && !veto::role_word(&f)
}

/// Every other occurrence of the whole names: the words of each name without its titles, at word boundaries (as a
/// substring in Han, kana and Hangul). A name of one word that is also a noun of a place is left to `words`, which
/// masks it only where it may stand ("Ms Park" is not repeated in "Hyde Park").
fn repeats(text: &Text, spans: &[(usize, usize)], words: &propagate::NameWords) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let mut names: Vec<String> = spans
        .iter()
        .map(|&(a, b)| {
            let core: Vec<&str> =
                text.sub(a, b).split_whitespace().filter(|w| !VOCAB.honorifics.has(&fold_word(w))).collect();
            core.join(" ")
        })
        .filter(|n| !n.is_empty() && repeatable(n) && !words.covers(n))
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let mut push = |n: &str, byte: usize| {
        let a = text.char_index(byte);
        let b = a + n.chars().count();
        let bounded = !n.chars().any(is_han) || uncased(n);
        if !bounded || ((a == 0 || !is_word_char(ch[a - 1])) && (b == ch.len() || !is_word_char(ch[b]))) {
            out.push((a, b));
        }
    };
    if names.len() <= FEW_NAMES {
        // a few names: a substring search each, cheaper than building an automaton
        for n in &names {
            for (byte, _) in text.as_str().match_indices(n.as_str()) {
                push(n, byte);
            }
        }
        return out;
    }
    // many names: one pass over the text for every name at once, so the cost does not grow with names x text
    let Ok(ac) = aho_corasick::AhoCorasick::new(&names) else { return vec![] };
    for m in ac.find_overlapping_iter(text.as_str()) {
        push(&names[m.pattern().as_usize()], m.start());
    }
    out
}

/// The most names `repeats` looks for one by one.
const FEW_NAMES: usize = 8;

/// The value of a labelled field of a family (key), as a span.
pub(crate) type ValueFn = fn(&Text, &Field, &str) -> Option<(usize, usize)>;
/// Spans of a type beyond the labelled fields, found from the names.
pub(crate) type ExtraFn = fn(&Text, &[Name]) -> Vec<(usize, usize, &'static str)>;

/// The matches of the category finders: the labelled values of `group` that `value` accepts (typed `prefix` +
/// the family key in capitals) and `extra`, in a text about a person, none overlapping `taken` or each other.
pub(crate) fn category_matches(
    text: &Text,
    cues: &Cues,
    taken: &[Match],
    (group, prefix): (Group, &str),
    value: ValueFn,
    extra: ExtraFn,
) -> Vec<Match> {
    let analysis = Analysis::of(text, cues);
    if analysis.labelled.categories.is_empty() && analysis.others.is_empty() && analysis.labelled.names.is_empty() {
        return vec![];
    }
    let names = analysis.names(taken);
    let anchored = !names.is_empty() || personal_id(taken);
    let mut spans: Vec<(usize, usize, String)> = vec![];
    for (f, bit) in analysis.categories() {
        let fam = LABELS.family(bit.trailing_zeros());
        if fam.group != group || !analysis.admits(f, &names, anchored) {
            continue;
        }
        if let Some((a, b)) = value(text, f, &fam.key) {
            spans.push((a, b, format!("{prefix}{}", fam.key.to_uppercase())));
        }
    }
    spans.extend(extra(text, &names).into_iter().map(|(a, b, k)| (a, b, k.to_owned())));
    spans.sort_unstable_by_key(|&(a, b, _)| (a, std::cmp::Reverse(b)));
    let fixed = SpanIndex::new(taken.iter().map(|m| (m.start, m.end)));
    let mut out: Vec<Match> = vec![];
    for (a, b, kind) in spans {
        if b > a && !fixed.overlaps(a, b) && out.last().is_none_or(|m| m.end <= a) {
            out.push(Match::new(a, b, kind, text.sub(a, b), Reason::Context));
        }
    }
    out
}

/// The PERSON matches of `text`, none overlapping `taken`.
fn persons(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    let analysis = Analysis::of(text, cues);
    let names = analysis.names(taken);
    let display = propagate::display_names(text, taken);
    let handles = taken.iter().filter(|m| m.kind == "EMAIL" || m.kind == "USERNAME");
    if names.is_empty() && display.is_empty() && handles.clone().next().is_none() {
        return vec![];
    }
    let ch = text.chars();
    let mut spans: Vec<(usize, usize)> = names.iter().map(|n| (with_titles(ch, n.start), n.end)).collect();
    let mut words = propagate::NameWords::default();
    for (n, &(a, b)) in names.iter().zip(&spans) {
        words.add_name(text.sub(a, b), n.source != Source::Prose);
    }
    for &(a, b) in &display {
        words.add_name(text.sub(a, b), true);
    }
    spans.extend(display);
    if handles.clone().next().is_some() {
        let pairs = propagate::NamePairs::of([(text, &analysis.words)]);
        for m in handles {
            words.add_handle(local_part(&m.value), &pairs);
        }
    }
    let fixed = SpanIndex::new(taken.iter().map(|m| (m.start, m.end)));
    // the names found and the words propagated from them are repeated, but not a word masked alone only in a person
    // context ("Porsche said" would mask "Porsche 911" again)
    let found = words.occurrences(text, &analysis.words, &fixed);
    spans.extend(found.iter().filter(|&&(a, b)| !words.in_run_only(text.sub(a, b))));
    let again = repeats(text, &spans, &words);
    spans.extend(found);
    spans.extend(again);
    spans.sort_unstable_by_key(|&(a, b)| (a, std::cmp::Reverse(b)));
    let mut out: Vec<Match> = vec![];
    for (a, b) in spans {
        if b <= a || fixed.overlaps(a, b) || out.last().is_some_and(|m| m.end > a) {
            continue;
        }
        out.push(Match::new(a, b, PERSON, text.sub(a, b), Reason::Context));
    }
    out
}

/// The local part of an e-mail address, or a handle as it is.
fn local_part(v: &str) -> &str {
    v.rsplit_once('@').map_or(v, |(l, _)| if l.is_empty() { v } else { l })
}

/// A span found in one text of a chat request.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Found<'a> {
    pub start: usize,
    pub end: usize,
    pub kind: &'a str,
    pub value: &'a str,
}

/// A `PERSON` span a text of a chat request gets from the names of the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Carried {
    /// The index of the text.
    pub text: usize,
    pub start: usize,
    pub end: usize,
    pub value: String,
}

/// The PERSON spans each text of a chat request gets from the names of the others: every given and family name of
/// a `PERSON` value and every name part of an `EMAIL` or `USERNAME` value of any text, wherever it occurs in a text
/// outside `found` (that text's spans).
pub(crate) fn across_texts(texts: &[&str], found: &[Vec<Found<'_>>]) -> Vec<Carried> {
    let texts: Vec<Text> = texts.iter().map(|t| Text::new(t)).collect();
    let words: Vec<prose::TextWords> = texts.iter().map(|t| prose::TextWords::of(t.chars())).collect();
    let mut names = propagate::NameWords::default();
    let handles = found.iter().flatten().any(|f| f.kind == "EMAIL" || f.kind == "USERNAME");
    let pairs =
        if handles { propagate::NamePairs::of(texts.iter().zip(&words)) } else { propagate::NamePairs::default() };
    for f in found.iter().flatten() {
        match f.kind {
            // a word masked alone in its text stands alone; a name of several words gives its family names in runs
            PERSON => names.add_name(f.value, !f.value.contains(char::is_whitespace)),
            "EMAIL" | "USERNAME" => names.add_handle(local_part(f.value), &pairs),
            _ => {}
        }
    }
    if names.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    for (k, (text, tw)) in texts.iter().zip(&words).enumerate() {
        let fixed = SpanIndex::new(found[k].iter().map(|f| (f.start, f.end)));
        out.extend(names.occurrences(text, tw, &fixed).into_iter().map(|(start, end)| Carried {
            text: k,
            start,
            end,
            value: text.sub(start, end).to_owned(),
        }));
    }
    out
}

/// The person-name finder ([`PERSON`]).
#[derive(Debug)]
pub struct Persons;

impl Detector for Persons {
    fn name(&self) -> &'static str {
        "persons"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        if !cues.categories().names {
            return vec![];
        }
        persons(text, cues, taken)
    }
}

#[cfg(test)]
mod tests;
