//! Names in running text, from the given names of `rules/names.toml` (the most frequent given names of six
//! languages) and the conventions of writing about people:
//!
//! - a given name before a surname: "Helen Achterberg, 52, retired", "María del Pilar Ibarra", "Owen T. Marsh";
//! - a title before a name: "Dr Quayle", "Frau Lindqvist", "Sra. Arrieta", "Dott.ssa Ferraguti";
//! - a given name alone in a person context: after a greeting, thanks or a verb of asking, telling, calling or
//!   meeting ("thanks Harriet", "talked to Rafael", "laut Henrik", "según Lorena"), before a verb of speaking or an
//!   English auxiliary ("Harriet said", "Rafael won't"), in a possessive before a family, health or document noun
//!   ("Harriet's visa", "la hermana de Lorena") (`context`).
//!
//! A given name that is also a common word, a month, a place or a brand ("May", "Will", "Grace", "Paris", "Mercedes"),
//! or that the text also writes in lower case, is a name only before a surname and never at the start of a
//! sentence. A name after a royal, saint or ship title, after an English "the", or before a place, building or
//! organisation noun ("Victoria Station", "Florence Nightingale Museum") names a thing, not a person (`things`).
mod context;
mod lists;
mod things;

use super::veto::rejected;
use super::vocab::{collect, VOCAB};
use crate::detectors::words::{fold_into, LowerWords};
pub(crate) use crate::detectors::words::{one_space, title_case, TextWords, Tok};
use crate::text::Text;
pub(crate) use lists::LISTS;
use things::{thing_word, PLACE_PREPS};

/// Contractions after a name: "Anna'll", "Tom'd", "Eva've".
const CONTRACTIONS: &[&str] = &["ll", "d", "ve", "re"];

/// Particles that do not open a run of particles: articles and prepositions that join a noun to a noun ("Art der
/// Ausführung", "Katrin Vogel den Vertrag"), not a family name to a name (which takes "van der", "von der", "de
/// la", "del").
const NOT_FIRST_PARTICLES: &[&str] = &["der", "den", "het", "ter", "ten", "te", "zu", "el", "la", "le", "e", "y", "op"];

/// Articles before a proper noun: a given name that is also a word after one names a thing ("la Sierra Dorada", "el
/// Real Madrid"). Folded.
const ARTICLES: &[&str] = &["the", "la", "el", "il", "lo", "le", "les", "los", "las", "der", "die", "das", "de", "het"];

/// A text as the running-text rules read it: its characters, its words and the words it writes in lower case, with
/// a scratch buffer for folding words.
pub(crate) struct Prose<'a> {
    ch: &'a [char],
    toks: &'a [Tok],
    lower: &'a LowerWords,
    /// Whether the text is written in a language that capitalises its nouns (German): it writes two of the
    /// function words of `noun_capitals` in lower case. Worked out on first use.
    nouns_capitalised: Option<bool>,
    buf: String,
}

/// A possessive or a contraction at the end of a word, and where its apostrophe is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Suffix {
    /// "Harriet's"
    Possessive(usize),
    /// "Harriet'll", "Tom'd"
    Contraction(usize),
}

impl Suffix {
    /// Where the apostrophe is: the end of the name.
    fn at(self) -> usize {
        match self {
            Suffix::Possessive(i) | Suffix::Contraction(i) => i,
        }
    }
}

/// A name of one or more words: from `start` to `end`, its last word at index `last`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NameRun {
    start: usize,
    end: usize,
    last: usize,
}

/// What follows a given name or a title.
enum Run {
    /// No surname-shaped word after it.
    None,
    /// The name runs to `end`, the end of the word at index `last`.
    Name { last: usize, end: usize },
    /// A place, building or organisation word follows: the words name a thing.
    Thing,
}

/// What lower-case words after a surname are.
enum Particles {
    /// A word that is no particle: the name ends before it.
    End,
    /// Particles without a surname after them.
    NoSurname,
    /// Particles, then the surname at word `at`; the last particle ends at `prev_end`.
    Surname { at: usize, prev_end: usize },
}

/// Whether position `s` starts a sentence, a line or a field value: only spaces, opening quotes, brackets and
/// bullets before it since the start of the text or a `.`, `!`, `?`, `:`, `;` or line break.
pub(crate) fn sentence_start(ch: &[char], s: usize) -> bool {
    let mut i = s;
    while i > 0 && (ch[i - 1] == ' ' || ch[i - 1] == '\t' || "\"'“‘«„(*•-–—>¡¿".contains(ch[i - 1])) {
        i -= 1;
    }
    i == 0 || ".!?…\n\r:;".contains(ch[i - 1])
}

/// The names in running text: (start, end) of each, in order.
pub(crate) fn prose_names(text: &Text, words: &TextWords) -> Vec<(usize, usize)> {
    let ch = text.chars();
    if !ch.iter().any(|c| c.is_uppercase()) {
        return vec![];
    }
    let mut p = Prose::new(ch, words);
    let mut out: Vec<(usize, usize)> = vec![];
    let mut k = 0;
    while k < p.toks.len() {
        let t = p.toks[k];
        if !ch[t.s].is_uppercase() && !ch[t.s].is_lowercase() {
            k += 1;
            continue;
        }
        if let Some(n) = p.after_title(k) {
            if !p.thing_after(n.last + 1, n.end) && !rejected(&collect(&ch[n.start..n.end]), "") {
                out.push((n.start, n.end));
            }
            k = n.last + 1;
            continue;
        }
        let (found, next) = p.given_at(k);
        out.extend(found);
        k = next;
    }
    out.sort_unstable();
    out
}

impl<'a> Prose<'a> {
    /// The text `ch` with its words.
    pub(crate) fn new(ch: &'a [char], words: &'a TextWords) -> Prose<'a> {
        Prose { ch, toks: &words.toks, lower: &words.lower, nouns_capitalised: None, buf: String::new() }
    }

    /// Whether the text capitalises its nouns (`nouns_capitalised`).
    fn nouns_capitalised(&mut self) -> bool {
        let (ch, lower) = (self.ch, self.lower);
        *self
            .nouns_capitalised
            .get_or_insert_with(|| LISTS.noun_capitals.iter().filter(|w| lower.has_folded(ch, w)).nth(1).is_some())
    }

    /// Whether the word `s..e` may be a surname: a capital, then letters with at least one in lower case ("Smith",
    /// "`McDonald`", "O'Connor"), or four capitals or more ("MÜLLER").
    fn surname_shape(&self, s: usize, e: usize) -> bool {
        let ch = self.ch;
        if e < s + 2 || !ch[s].is_uppercase() {
            return false;
        }
        let letters = ch[s..e].iter().filter(|c| c.is_alphabetic()).count();
        ch[s..e].iter().any(|c| c.is_lowercase()) || letters >= 4
    }

    /// The possessive or contraction at the end of a word ("Harriet's", "Harriet'll").
    fn suffix(&self, t: Tok) -> Option<Suffix> {
        let ch = self.ch;
        let ap = (t.s + 2..t.e).rev().find(|&k| matches!(ch[k], '\'' | '’'))?;
        let rest: String = ch[ap + 1..t.e].iter().collect::<String>().to_lowercase();
        if rest == "s" {
            Some(Suffix::Possessive(ap))
        } else if CONTRACTIONS.contains(&rest.as_str()) {
            Some(Suffix::Contraction(ap))
        } else {
            None
        }
    }

    /// The start of a word after an elided article or preposition ("d'Anna", "dell'Anna", "l'Ana").
    fn after_elision(&self, t: Tok) -> usize {
        let ch = self.ch;
        if !ch[t.s].is_lowercase() {
            return t.s;
        }
        match (t.s..t.e.min(t.s + 6)).find(|&k| matches!(ch[k], '\'' | '’')) {
            Some(ap) if ap + 1 < t.e && ch[ap + 1].is_uppercase() => ap + 1,
            _ => t.s,
        }
    }

    /// The surname run after the word `from - 1`, ending at `prev_end`: up to three capitalised words, with
    /// lower-case particles ("de la", "van der") and middle initials ("F.") between them. A possessive "'s" is left
    /// out of the last word. In a text whose nouns are capitalised, a capitalised word after a surname joins the run
    /// only when it is a given name or follows a particle: "Anna Schmidt Bescheid" is a name and a noun.
    fn surname_run(&mut self, from: usize, mut prev_end: usize) -> Run {
        let (ch, toks) = (self.ch, self.toks);
        let lists = &*LISTS;
        let mut last: Option<(usize, usize)> = None;
        let name = |last: Option<(usize, usize)>| last.map_or(Run::None, |(last, end)| Run::Name { last, end });
        let mut k = from;
        let mut words = 0;
        let mut after_particle = false;
        let mut surname = false;
        while k < toks.len() && words < 3 {
            let t = toks[k];
            if !one_space(ch, prev_end, t.s) {
                break;
            }
            if t.e == t.s + 1 && ch[t.s].is_uppercase() && ch.get(t.e) == Some(&'.') {
                prev_end = t.e + 1; // a middle initial
                k += 1;
                continue;
            }
            if ch[t.s].is_lowercase() {
                match self.particles(k, prev_end) {
                    Particles::End => return name(last),
                    Particles::NoSurname => break,
                    Particles::Surname { at, prev_end: pe } => {
                        k = at;
                        prev_end = pe;
                        after_particle = true;
                        continue;
                    }
                }
            }
            let (end, possessive) = match self.suffix(t) {
                Some(Suffix::Possessive(ap)) => (ap, true),
                Some(Suffix::Contraction(_)) => break,
                None => (t.e, false),
            };
            if !self.surname_shape(t.s, end) {
                break;
            }
            fold_into(&mut self.buf, &ch[t.s..end]);
            if thing_word(&self.buf) {
                return Run::Thing;
            }
            if lists.post_titles.has(self.buf.split(['\'', '’']).next().unwrap_or(&self.buf)) {
                break;
            }
            let given = lists.given.has(&self.buf);
            if surname && !after_particle && !given && self.nouns_capitalised() {
                break;
            }
            surname |= !given;
            after_particle = false;
            last = Some((k, end));
            words += 1;
            prev_end = end;
            k += 1;
            if possessive {
                break;
            }
        }
        name(last)
    }

    /// The lower-case words from word `k` (after `prev_end`): name particles before a surname ("de la", "van der"),
    /// or a word that ends the name.
    fn particles(&mut self, k: usize, prev_end: usize) -> Particles {
        let (ch, toks) = (self.ch, self.toks);
        let mut j = k;
        let mut pe = prev_end;
        while j < toks.len() && j < k + 3 && ch[toks[j].s].is_lowercase() && one_space(ch, pe, toks[j].s) {
            fold_into(&mut self.buf, &ch[toks[j].s..toks[j].e]);
            let opens = j == k && NOT_FIRST_PARTICLES.contains(&self.buf.as_str());
            if !VOCAB.particles.has(&self.buf) || LISTS.and_words.has(&self.buf) || opens {
                return Particles::End;
            }
            pe = toks[j].e;
            j += 1;
        }
        if j == k || j >= toks.len() || !one_space(ch, pe, toks[j].s) || !self.surname_shape(toks[j].s, toks[j].e) {
            return Particles::NoSurname;
        }
        Particles::Surname { at: j, prev_end: pe }
    }

    /// Whether the word `s..end` is a given name of the list (each part of a hyphenated one).
    fn given_name(&mut self, s: usize, end: usize) -> bool {
        if !title_case(self.ch, s, end) || end - s > 20 {
            return false;
        }
        let l = &*LISTS;
        fold_into(&mut self.buf, &self.ch[s..end]);
        if l.given.has(self.buf.as_str()) {
            return true;
        }
        self.buf.contains('-') && self.buf.split('-').all(|p| l.given.has(p))
    }

    /// A name after a title at word `k`: the title is a word of `titles` written with a capital (its dot after it),
    /// the name one to three capitalised words after one space. "Dr" after a capitalised word on the same line is a
    /// street ("Oak Dr").
    fn after_title(&mut self, k: usize) -> Option<NameRun> {
        let (ch, toks) = (self.ch, self.toks);
        let lists = &*LISTS;
        let t = toks[k];
        if !ch[t.s].is_uppercase() || (t.e - t.s >= 2 && ch[t.s + 1].is_uppercase()) {
            return None;
        }
        let dot = ch.get(t.e) == Some(&'.');
        fold_into(&mut self.buf, &ch[t.s..t.e]);
        let bare = self.buf.clone();
        if dot {
            self.buf.push('.');
        }
        if !(lists.titles.has(&self.buf) || lists.titles.has(&bare)) {
            return None;
        }
        if bare == "dr" && self.word_before(k).is_some_and(|p| ch[toks[p].s].is_uppercase()) {
            return None;
        }
        let title_end = t.e + usize::from(dot);
        let next = *toks.get(k + 1)?;
        if !one_space(ch, title_end, next.s) || !self.surname_shape(next.s, next.e) {
            return None;
        }
        fold_into(&mut self.buf, &ch[next.s..next.e]);
        if lists.title_brands.has(&self.buf) {
            return None;
        }
        match self.surname_run(k + 1, title_end) {
            Run::Name { last, end } => Some(NameRun { start: next.s, end, last }),
            Run::None | Run::Thing => None,
        }
    }

    /// The name that starts at word `k` when it is a given name of the list (with its surname run, or alone in a
    /// person context), and the word to go on from.
    fn given_at(&mut self, k: usize) -> (Option<(usize, usize)>, usize) {
        let lists = &*LISTS;
        let t = self.toks[k];
        let s = self.after_elision(t);
        let suf = self.suffix(t);
        let end = suf.map_or(t.e, Suffix::at);
        if !self.given_name(s, end) || lists.saints.has(&self.buf) || lists.calendar.has(&self.buf) {
            return (None, k + 1);
        }
        let common = lists.common.has(&self.buf) || self.lower.has(self.ch, &collect(&self.ch[s..end]));
        let place = lists.places.has(&self.buf);
        if self.thing_before(k) {
            return (None, k + 1);
        }
        let run = if suf.is_none() { self.surname_run(k + 1, end) } else { Run::None };
        match run {
            Run::Name { last, end: e } => {
                let ok = self.full_name(k, NameRun { start: s, end: e, last }, common);
                (ok.then_some((s, e)), last + 1)
            }
            Run::None if !common && self.person_context(k, end, suf, place) => (Some((s, end)), k + 1),
            Run::None | Run::Thing => (None, k + 1),
        }
    }

    /// Whether the word `k`, standing alone, is in a person context whose cue does not also go with a place or a
    /// company ("thanks Haugen", "Haugen said"; not "Ford is", "flights to Washington").
    pub(crate) fn alone_in_person_context(&mut self, k: usize) -> bool {
        let t = self.toks[k];
        let suf = self.suffix(t);
        let end = suf.map_or(t.e, Suffix::at);
        self.person_context(k, end, suf, true)
    }

    /// Whether the word just before word `k` is written with a capital inside a sentence, and is no title, given
    /// name or conjunction: the name is part of a longer proper noun ("Ermita Rosa Blanca").
    fn inside_proper_noun(&mut self, k: usize) -> bool {
        let Some(prev) = self.word_before(k) else { return false };
        let (ch, word) = (self.ch, self.toks[prev]);
        if !ch[word.s].is_uppercase() || sentence_start(ch, word.s) {
            return false;
        }
        fold_into(&mut self.buf, &ch[word.s..word.e]);
        let (lists, folded) = (&*LISTS, &self.buf);
        !(lists.titles.has(folded)
            || lists.given.has(folded.as_str())
            || lists.and_words.has(folded)
            || VOCAB.honorifics.has(folded))
    }

    /// Whether a given name (word `k`) with the surname run `n` is a person's name. A given name that is also a word
    /// (`common`) needs a surname written like one ("Gene BRCA" is a gene), may not open a sentence, follow an
    /// article or a capitalised word ("la Sierra Dorada", "Ermita Rosa Blanca"). No name is followed by a place word
    /// or a regnal number ("Stanisław II"), or is a brand's or a character's, and a place noun that is also a family
    /// name ends a name only after a plain given name and no preposition of place ("Anna Hall"; not "Victoria Park",
    /// "at Albert Hall").
    fn full_name(&mut self, k: usize, n: NameRun, common: bool) -> bool {
        let ch = self.ch;
        if n.last == k + 1 && self.place_surname(k, n, common) {
            return false;
        }
        if common {
            let mixed = ch[self.toks[n.last].s..n.end].iter().any(|c| c.is_lowercase());
            let article = self.word_before(k).is_some_and(|p| {
                fold_into(&mut self.buf, &ch[self.toks[p].s..self.toks[p].e]);
                ARTICLES.contains(&self.buf.as_str())
            });
            if !mixed || article || sentence_start(ch, n.start) || self.inside_proper_noun(k) {
                return false;
            }
        }
        if self.phrases_before(k).iter().any(|p| PLACE_PREPS.contains(&p.as_str())) {
            return false; // "jusqu'à Pierre Curie"
        }
        let after: String = ch[n.end..ch.len().min(n.end + 24)].iter().collect();
        !self.regnal(n.end)
            && !self.thing_after(n.last + 1, n.end)
            && !self.brand(n.start, n.end)
            && !rejected(&collect(&ch[n.start..n.end]), &after)
    }
    /// Whether the word after a given name (word `k`, its run `n`) is a place noun that is also a family name, and
    /// the two name a place: the given name is also a word or a place (`common`), or a preposition of place or an
    /// English "the" is just before it ("Victoria Park", "Grace Church", "at Albert Hall").
    fn place_surname(&mut self, k: usize, n: NameRun, common: bool) -> bool {
        let ch = self.ch;
        let last = self.toks[n.last];
        fold_into(&mut self.buf, &ch[last.s..n.end]);
        if !LISTS.place_surnames.has(&self.buf) {
            return false;
        }
        let first = self.toks[k];
        let start = self.after_elision(first);
        fold_into(&mut self.buf, &ch[start..first.e]);
        common
            || LISTS.places.has(&self.buf)
            || self.word_before(k).is_some_and(|p| {
                let t = self.toks[p];
                fold_into(&mut self.buf, &ch[t.s..t.e]);
                LISTS.at_words.has(&self.buf)
            })
    }
}

#[cfg(test)]
mod tests;
