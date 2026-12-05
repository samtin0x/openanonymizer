//! The vetoes of a name in running text: the words around it that make it a place's, a building's, a thing's or a
//! brand's name, and the regnal numbers of monarchs, popes and ships.
use super::{Prose, LISTS};
use crate::detectors::person::labels::label_word;
use crate::detectors::person::veto::organisation;
use crate::detectors::person::vocab::{collect, fold_word, VOCAB};
use crate::detectors::words::{fold_into, one_space, Tok};

/// The most capitalised words between a name and the place noun it is part of ("Hospital Universitari Doctor
/// Josep Trueta").
const MAX_PLACE_RUN: usize = 3;

/// French "as far as": a full name after it names a place, a stop or a station ("jusqu'à Pierre Curie"). The
/// other prepositions of motion also go with a person ("ran into Maria", "nach Anna gefragt"). Folded.
pub(super) const PLACE_PREPS: &[&str] = &["jusqu'a", "jusqu’a"];

/// Elided articles and prepositions before a noun ("l'aéroport", "all'istituto", "dell'ospedale"). Folded.
const ELIDED: &[&str] = &["l", "d", "all", "dall", "dell", "nell", "sull", "coll", "qu", "un", "j", "s", "c"];

/// The start of the noun after an elided article or preposition of word `t` ("l'aéroport" -> "aéroport").
pub(super) fn after_article(ch: &[char], t: Tok) -> usize {
    let Some(ap) = (t.s + 1..t.e.min(t.s + 6)).find(|&k| matches!(ch[k], '\'' | '’')) else { return t.s };
    let prefix = &ch[t.s..ap];
    let elided = ELIDED.iter().any(|e| {
        e.len() == prefix.len() && e.chars().zip(prefix).all(|(a, &b)| b.to_lowercase().eq(std::iter::once(a)))
    });
    if ap + 1 < t.e && elided {
        ap + 1
    } else {
        t.s
    }
}

/// Whether the folded word starts with a stem of `place_stems` ("repulotérről", "koprusu'nu").
fn place_stem(f: &str) -> bool {
    LISTS.place_stems.iter().any(|p| f.starts_with(p.as_str()))
}

/// Whether the folded word ends a name before it as a place, building, organisation, date or label word.
pub(super) fn thing_word(f: &str) -> bool {
    let l = &*LISTS;
    let v = &*VOCAB;
    let f = f.split(['\'', '’']).next().unwrap_or(f);
    // the last part of a compound: "Gutenberg-Universität", "Schiller-Gymnasium"
    let part = f.rsplit('-').next().unwrap_or(f);
    if part.len() < f.len() && (l.place.has(part) || l.named_after.has(part)) {
        return true;
    }
    l.place.has(f)
        || place_stem(f)
        || l.calendar.has(f)
        || v.org_nouns.has(f)
        || v.job_words.has(f)
        || v.event_nouns.has(f)
        || v.legal_forms.has(&f.replace('.', ""))
        || organisation(f)
        || label_word(f)
}

impl Prose<'_> {
    /// Whether a thing word, a legal form or `&` follows the end of a name (`end`, word `next` after it): "Anna
    /// Freud Centre", "Ben & Jerry's".
    pub(super) fn thing_after(&mut self, next: usize, end: usize) -> bool {
        let (ch, toks) = (self.ch, self.toks);
        if ch[end..].starts_with(&[' ', '&']) {
            return true;
        }
        if ch[end..].starts_with(&[' ', '–', ' ']) || ch[end..].starts_with(&[' ', '-', ' ']) {
            // "Tomás Berrocal – Hospital": a stop or a station named after a person and a place
            return toks.get(next).is_some_and(|t| {
                t.s == end + 3 && ch[t.s].is_uppercase() && {
                    fold_into(&mut self.buf, &ch[t.s..t.e]);
                    thing_word(&self.buf) || LISTS.named_after.has(&self.buf)
                }
            });
        }
        let Some(t) = toks.get(next) else { return false };
        let gap = &ch[end..t.s];
        let possessive_gap = gap.len() == 3 && matches!(gap[0], '\'' | '’') && gap[1] == 's' && gap[2] == ' ';
        if !(one_space(ch, end, t.s) || possessive_gap) {
            return false;
        }
        fold_into(&mut self.buf, &ch[t.s..t.e]);
        if ch[t.s].is_lowercase() {
            return LISTS.street_after.has(&self.buf);
        }
        thing_word(&self.buf)
    }

    /// The index of the word before word `k`, if it is just before it, separated only by spaces and opening quotes.
    pub(super) fn word_before(&self, k: usize) -> Option<usize> {
        let (ch, toks) = (self.ch, self.toks);
        let p = k.checked_sub(1)?;
        let gap = &ch[toks[p].e..toks[k].s];
        let spaces = gap.iter().filter(|&&c| c == ' ' || c == '\u{a0}').count();
        (spaces <= 1 && gap.iter().all(|&c| c == ' ' || c == '\u{a0}' || "\"“„«‹'‘".contains(c))).then_some(p)
    }

    /// Whether the words before word `k` make it a thing's or a public figure's name: a royal or saint title or an
    /// English "the" just before it, a capitalised place or organisation word just before it ("Hotel Maria"), or a
    /// noun of a place named after a person before it in the same run of words, over capitalised words and particles
    /// ("Estadi Municipal Pau Ferrer", "calle de Tomás Berrocal", "Flughafen Neustadt Karl Wendel"), also
    /// after an elided article ("l'aéroport Charles de Gaulle", "all'istituto Mario Negri").
    pub(crate) fn thing_before(&mut self, k: usize) -> bool {
        let l = &*LISTS;
        let ch = self.ch;
        let mut j = k;
        let mut caps = 0;
        while let Some(p) = self.word_before(j) {
            let t = self.toks[p];
            let t = Tok { s: after_article(ch, t), e: t.e };
            fold_into(&mut self.buf, &ch[t.s..t.e]);
            let buf = &self.buf;
            let upper = ch[t.s].is_uppercase();
            if j == k {
                // "MS Estonia" is a ship, "Ms Jones" a person
                let title = l.titles.has(buf) && ch[t.s..t.e].iter().any(|c| c.is_lowercase());
                if upper && ((l.royal.has(buf) && !title) || l.place.has(buf) || VOCAB.org_nouns.has(buf)) {
                    return true;
                }
                if l.thing_articles.has(buf) {
                    return true;
                }
            }
            if l.named_after.has(buf) {
                return true;
            }
            if upper {
                caps += 1;
                if caps > MAX_PLACE_RUN {
                    return false;
                }
            } else if !(VOCAB.particles.has(buf) || l.of_words.has(buf)) {
                return false;
            }
            j = p;
        }
        false
    }

    /// Whether the name `s..e` is a brand's or a character's ("Calvin Klein"), or starts with one ("Alfa Romeo
    /// Giulia"), allowing a case ending of up to three letters ("Harry Pottert").
    pub(super) fn brand(&self, s: usize, e: usize) -> bool {
        let brands = &LISTS.brands;
        let f = fold_word(&collect(&self.ch[s..e]));
        (0..=3)
            .any(|cut| f.is_char_boundary(f.len().saturating_sub(cut)) && brands.has(&f[..f.len().saturating_sub(cut)]))
            || f.match_indices(' ').any(|(i, _)| brands.has(&f[..i]))
    }

    /// Whether a regnal number of two to five letters follows the end of a name: " II", " XVI" (a pope, a monarch,
    /// a ship). A single "I", "V" or "X" may be a word or an initial.
    pub(super) fn regnal(&self, e: usize) -> bool {
        let ch = self.ch;
        if ch.get(e) != Some(&' ') {
            return false;
        }
        let n = ch[e + 1..].iter().take_while(|c| matches!(c, 'I' | 'V' | 'X')).count();
        (2..=5).contains(&n) && ch.get(e + 1 + n).is_none_or(|c| !c.is_alphanumeric())
    }
}
