//! What the engine does with the tagger's entities after [`decode`](super::decode): the rules win, and the model
//! only adds.
//!
//! - **Skip:** a text with no run of two letters outside the rule and judge matches is not tagged (a name needs
//!   letters).
//! - **Person veto** (`detectors::person::veto`, the rules' own): a name with a legal form ("Acme Ltd")
//!   becomes an organisation; placeholders, organisation and department nouns, domains, job and role words, a lone
//!   all-caps word and the like are dropped.
//! - **Common words** (`rules/ner.toml`): a person that is one lower-case word of `common_words` ("will", "may",
//!   "mark") needs at least `common_word_score`.
//! - **Generic organisations:** an organisation that is only a generic noun ("the team", "support"), a weekday or a
//!   month is dropped.
//! - **Titles:** a title just before a person's name joins its span, as for the rules.
//! - **Rules first:** a span that lies inside a street name, or overlaps a rule or judge match of another type, is
//!   dropped. A span that overlaps only matches of its own type (a rule's `PERSON` for a person) extends them when
//!   it covers them all ("Dear Sophie, ... Sophie Martin-Leclerc": the model's whole name replaces the rule's
//!   "Sophie"); otherwise the rule matches stay, and the span only confirms the name.
//! - **Propagation:** a person's whole name (and its lower-case form, unless it is one common word such as "Will")
//!   is masked wherever else it occurs in the text, never word by word. Names that only confirm a rule's match are
//!   propagated too.
use super::{decode, Entity, EntityKind, Settings, Tagged, Tagger, ORGANIZATION};
use crate::detectors::person::vocab::{fold_word, is_han, is_word_char, uncased, Words};
use crate::detectors::person::{legal_form, rejected, repeatable, with_titles, PERSON};
use crate::detectors::{Match, NamePart, Reason, SpanIndex};
use crate::error::Error;
use crate::judge::candidates::streets;
use crate::rules;
use crate::text::chars::is_alphabetic;
use crate::text::Text;
use std::sync::LazyLock;

/// The characters after a name that are checked for a legal form ("Echeverría, S.L.").
const AFTER: usize = 24;

struct Lists {
    common_words: Words,
    common_word_score: f64,
    org_generic: Words,
    calendar_words: Words,
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| Lists {
    common_words: Words::load_list("ner.common_words"),
    common_word_score: rules::words::<f64>("ner.common_word_score"),
    org_generic: Words::load_list("ner.org_generic"),
    calendar_words: Words::load_list("ner.calendar_words"),
});

/// What the name finder reports for one text.
#[derive(Debug, Default)]
pub(crate) struct Found {
    /// The model's PERSON and ORGANIZATION matches. None overlaps a rule or judge match, except one that covers
    /// rule matches of its own type and so replaces them in the overlap resolution.
    pub(crate) matches: Vec<Match>,
    /// Every decoded entity with its score, before the thresholds (for the golden and parity checks).
    pub(crate) entities: Vec<Entity>,
    /// False when only the start of the text was tagged (the rest has the rule and judge matches alone).
    pub(crate) complete: bool,
}

/// The model's names in the prepared text `text`, given the rule and judge matches `taken`.
///
/// # Errors
/// [`Error::Judge`] when the tagger fails or returns tokens that do not fit the text.
pub(crate) fn find(text: &Text, taken: &[Match], tagger: &dyn Tagger, settings: Settings) -> Result<Found, Error> {
    if !letters_outside(text, taken) {
        crate::observe::count("ner_skipped", 1);
        return Ok(Found { complete: true, ..Found::default() });
    }
    let mut tagged = tagger.tag(text.as_str())?;
    check(text, &tagged)?;
    crate::observe::count("ner_texts", 1);
    crate::observe::count("ner_windows", tagged.windows);
    crate::observe::count("ner_tokens", tagged.tokens.len());
    if !settings.persons {
        tagged.emit.retain(|h| h != "GIVEN" && h != "FAMILY");
    }
    let decoded = decode(text.chars(), &tagged, settings.thresholds, true);
    let taken_by = Taken::new(taken);
    let streets = SpanIndex::new(streets(text));
    let mut kept: Vec<(Entity, usize)> = vec![];
    // people the rules already mask exactly as the model reads them: not matched again, but propagated
    let mut confirmed: Vec<Entity> = vec![];
    let mut vetoed = 0;
    for e in decoded.kept {
        let Some((e, start)) = screen(text, e, settings).filter(|(e, _)| !streets.covers(e.start, e.end)) else {
            vetoed += 1;
            continue;
        };
        match taken_by.place(&e, start) {
            Place::Free(start) => kept.push((e, start)),
            Place::Confirms => {
                vetoed += 1;
                confirmed.push(e);
            }
            Place::Clashes => vetoed += 1,
        }
    }
    crate::observe::count("ner_vetoed", vetoed);
    let mut matches: Vec<Match> = kept.iter().map(|(e, start)| model_match(text, e, *start)).collect();
    let spans = SpanIndex::new(matches.iter().map(|m| (m.start, m.end)).chain(taken.iter().map(|m| (m.start, m.end))));
    let persons: Vec<&Entity> =
        kept.iter().map(|(e, _)| e).chain(&confirmed).filter(|e| e.kind == EntityKind::Person).collect();
    matches.extend(propagate(text, &persons, &spans));
    matches.sort_by_key(|m| m.start);
    crate::observe::count("ner_person", matches.iter().filter(|m| m.kind == PERSON).count());
    crate::observe::count("ner_org", matches.iter().filter(|m| m.kind == ORGANIZATION).count());
    Ok(Found { matches, entities: decoded.entities, complete: tagged.complete })
}

/// The rule and judge matches a model span is placed beside.
struct Taken {
    all: SpanIndex,
    /// The rule matches of the tagger's types, by type, and every other match.
    persons: SpanIndex,
    not_persons: SpanIndex,
    orgs: SpanIndex,
    not_orgs: SpanIndex,
}

/// Where a kept entity goes beside the rule and judge matches.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    /// It is a match of its own from this start (a joined title included). It may cover matches of its type,
    /// which the overlap resolution then drops for it (it is longer).
    Free(usize),
    /// It overlaps only matches of its type and adds nothing to them (the same span, or it does not cover them).
    Confirms,
    /// It overlaps a match of another type.
    Clashes,
}

impl Taken {
    fn new(taken: &[Match]) -> Taken {
        let index =
            |keep: &dyn Fn(&Match) -> bool| SpanIndex::new(taken.iter().filter(|m| keep(m)).map(|m| (m.start, m.end)));
        Taken {
            all: index(&|_| true),
            persons: index(&|m| m.kind == PERSON),
            not_persons: index(&|m| m.kind != PERSON),
            orgs: index(&|m| m.kind == ORGANIZATION),
            not_orgs: index(&|m| m.kind != ORGANIZATION),
        }
    }

    /// Where `e` goes, with `start` the start of its match when a title before the name joins it.
    fn place(&self, e: &Entity, start: usize) -> Place {
        if !self.all.overlaps(e.start, e.end) {
            return Place::Free(if self.all.overlaps(start, e.start) { e.start } else { start });
        }
        let (same, other) = match e.kind {
            EntityKind::Person => (&self.persons, &self.not_persons),
            EntityKind::Organization => (&self.orgs, &self.not_orgs),
            EntityKind::Location => return Place::Clashes,
        };
        if other.overlaps(e.start, e.end) {
            return Place::Clashes;
        }
        let start = if other.overlaps(start, e.start) { e.start } else { start };
        // a match of its type that starts before the span and ends in it, or starts in it and ends after it
        let crosses = |p: usize| p > 0 && same.covers(p - 1, p + 1);
        if crosses(start) || crosses(e.end) || same.covers(start, e.end) {
            Place::Confirms
        } else {
            Place::Free(start)
        }
    }
}

/// Whether `text` has a run of two letters outside the spans of `taken`.
fn letters_outside(text: &Text, taken: &[Match]) -> bool {
    let fixed = SpanIndex::new(taken.iter().map(|m| (m.start, m.end)));
    let mut run = 0;
    for (i, &c) in text.chars().iter().enumerate() {
        run = if is_alphabetic(c) && !fixed.overlaps(i, i + 1) { run + 1 } else { 0 };
        if run >= 2 {
            return true;
        }
    }
    false
}

/// [`Error::Judge`] when a token lies outside the text or has another number of heads than the tagger names.
fn check(text: &Text, tagged: &Tagged) -> Result<(), Error> {
    let heads = tagged.heads.len();
    match tagged.tokens.iter().find(|t| t.start > t.end || t.end > text.len() || t.probs.len() != heads) {
        Some(t) => Err(Error::Judge {
            message: format!(
                "the tagger returned a token at {}..{} with {} heads for a text of {} characters and {heads} heads",
                t.start,
                t.end,
                t.probs.len(),
                text.len()
            ),
        }),
        None => Ok(()),
    }
}

/// A kept entity after the vetoes, with the start of its match (a title before a person's name joins it); None
/// when it is dropped.
fn screen(text: &Text, mut e: Entity, settings: Settings) -> Option<(Entity, usize)> {
    let value = text.sub(e.start, e.end);
    let line_end = text.line_end(e.end).min(e.end + AFTER);
    let after = text.sub(e.end, line_end.max(e.end));
    let lists = &*LISTS;
    match e.kind {
        EntityKind::Person if legal_form(value, after) => {
            e.kind = EntityKind::Organization;
            e.parts.clear();
            let start = e.start;
            Some((e, start))
        }
        EntityKind::Person => {
            if rejected(value, after) {
                return None;
            }
            let common = !value.chars().any(char::is_uppercase)
                && !value.chars().any(char::is_whitespace)
                && lists.common_words.has(&fold_word(value));
            if common && e.score < settings.thresholds.person.max(lists.common_word_score) {
                return None;
            }
            let start = with_titles(text.chars(), e.start);
            Some((e, start))
        }
        EntityKind::Organization => {
            let f = fold_word(value.trim());
            if lists.org_generic.has(&f) || lists.calendar_words.has(&f) {
                return None;
            }
            let start = e.start;
            Some((e, start))
        }
        EntityKind::Location => None,
    }
}

/// The match of a kept entity, from `start` (before a joined title).
fn model_match(text: &Text, e: &Entity, start: usize) -> Match {
    Match::new(start, e.end, e.kind.as_str(), text.sub(start, e.end), Reason::Model).with_parts(e.parts.clone())
}

/// The other occurrences of every person's whole name (as written, and in lower case unless it is one common
/// word), outside `spans`, each with the name's parts moved to it.
fn propagate(text: &Text, persons: &[&Entity], spans: &SpanIndex) -> Vec<Match> {
    let ch = text.chars();
    let mut out: Vec<Match> = vec![];
    for e in persons {
        let name = text.sub(e.start, e.end);
        if !repeatable(name) {
            continue;
        }
        let lower = name.to_lowercase();
        let mut forms = vec![name.to_owned()];
        // "Will" or "Mark" alone in lower case is a common word far more often than the person
        let common = !name.chars().any(char::is_whitespace) && LISTS.common_words.has(&fold_word(name));
        if lower != name && lower.chars().count() == name.chars().count() && !common {
            forms.push(lower);
        }
        for form in &forms {
            let len = form.chars().count();
            let bounded = !form.chars().any(is_han) || uncased(form);
            for (byte, _) in text.as_str().match_indices(form.as_str()) {
                let a = text.char_index(byte);
                let b = a + len;
                let whole =
                    !bounded || ((a == 0 || !is_word_char(ch[a - 1])) && (b == ch.len() || !is_word_char(ch[b])));
                if !whole || spans.overlaps(a, b) || out.iter().any(|m| m.start < b && a < m.end) {
                    continue;
                }
                let parts = e
                    .parts
                    .iter()
                    .map(|p| NamePart { start: p.start - e.start + a, end: p.end - e.start + a, kind: p.kind })
                    .collect();
                out.push(Match::new(a, b, PERSON, text.sub(a, b), Reason::Model).with_parts(parts));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(start: usize, end: usize) -> Entity {
        Entity { start, end, kind: EntityKind::Person, score: 0.9, parts: vec![] }
    }

    fn taken(spans: &[(usize, usize, &str)]) -> Taken {
        let ms: Vec<Match> = spans.iter().map(|&(a, b, k)| Match::new(a, b, k, "", Reason::Context)).collect();
        Taken::new(&ms)
    }

    #[test]
    fn a_span_that_covers_rule_names_of_its_type_is_free() {
        let t = taken(&[(10, 16, PERSON), (30, 40, "EMAIL")]);
        assert_eq!(t.place(&person(0, 5), 0), Place::Free(0), "no overlap");
        assert_eq!(t.place(&person(10, 25), 10), Place::Free(10), "covers the rule's name and goes on");
        assert_eq!(t.place(&person(12, 25), 6), Place::Free(6), "a joined title that covers it");
        assert_eq!(t.place(&person(10, 16), 10), Place::Confirms, "the same span");
        assert_eq!(t.place(&person(12, 16), 12), Place::Confirms, "inside the rule's name");
        assert_eq!(t.place(&person(12, 20), 12), Place::Confirms, "crosses its start");
        assert_eq!(t.place(&person(5, 12), 5), Place::Confirms, "crosses its end");
        assert_eq!(t.place(&person(14, 35), 14), Place::Clashes, "also overlaps an e-mail");
        assert_eq!(t.place(&person(41, 50), 36), Place::Free(41), "a title over an e-mail does not join");
    }

    #[test]
    fn only_the_same_type_is_extended() {
        let t = taken(&[(10, 16, PERSON)]);
        let org = Entity { kind: EntityKind::Organization, ..person(10, 25) };
        assert_eq!(t.place(&org, 10), Place::Clashes);
        let t = taken(&[(10, 16, ORGANIZATION)]);
        assert_eq!(t.place(&org, 10), Place::Free(10));
        assert_eq!(t.place(&person(10, 25), 10), Place::Clashes);
    }
}
