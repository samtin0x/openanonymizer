//! What stands before a phone candidate: the cue bound to it, the nearest phone hint and the nearest word that
//! names another kind of number, and the checks on the words between a hint and the number.

use crate::cues::{Cue, Cues, HintLabel, NEG};
use crate::detectors::identity::binding::{
    bound_cue, crosses_field, number_word, process_head, NUM_STEM, PLACE, PROC_WORD, WORD,
};
use crate::detectors::identity::contextual::labels::opens_clause;
use crate::detectors::identity::runs::runs;
use crate::detectors::identity::{LazyRx, CUE_WINDOW, HINT_WINDOW};
use crate::detectors::{Match, Reason, SpanIndex};
use crate::text::Text;
use crate::util::split_ws;
use crate::{rule, rx};
use std::cell::OnceCell;

static LONG_WORD: LazyRx = rule!("phone.long_word");
static ACRONYM: LazyRx = rule!("phone.acronym");
static LABEL_END: LazyRx = rule!("phone.label_end");
static OF_NEXT: LazyRx = rule!("phone.of_next");
static LINK_WORD: LazyRx = rule!("phone.link_word");
static COLON_GAP: LazyRx = rx!(r"[ \t]*:?[ \t]*");

/// The text, its cues and the matches found before the phone finders, with the lookups computed on first use.
pub(super) struct PhoneCtx<'a> {
    pub text: &'a Text,
    pub cues: &'a Cues,
    pub taken: &'a [Match],
    /// value runs and earlier matches: a cue does not bind across one of them
    blockers: OnceCell<Vec<(usize, usize)>>,
    /// the earlier matches a checksum or an identifier shape backs
    validated: OnceCell<SpanIndex>,
}

impl<'a> PhoneCtx<'a> {
    pub(super) fn new(text: &'a Text, cues: &'a Cues, taken: &'a [Match]) -> PhoneCtx<'a> {
        PhoneCtx { text, cues, taken, blockers: OnceCell::new(), validated: OnceCell::new() }
    }

    /// Whether `a..b` overlaps an earlier match that a checksum or an identifier shape backs.
    pub(super) fn overlaps_validated(&self, a: usize, b: usize) -> bool {
        self.validated
            .get_or_init(|| {
                let backed = self.taken.iter().filter(|t| matches!(t.reason, Reason::Checksum | Reason::Shape));
                SpanIndex::new(backed.map(|t| (t.start, t.end)))
            })
            .overlaps(a, b)
    }

    /// The cue bound to the number at `a`: the nearest cue before it, unless something between them names another
    /// object.
    pub(super) fn cue(&self, a: usize) -> Option<Cue> {
        self.cues.before(a, CUE_WINDOW)?;
        let blockers = self.blockers.get_or_init(|| {
            let mut v = runs(self.text, self.cues);
            v.extend(self.taken.iter().map(|t| (t.start, t.end)));
            v.sort_unstable();
            v
        });
        bound_cue(self.text, self.cues, a, blockers, None)
    }

    /// The nearest of `ends` before `a`, within the hint window and the same field.
    fn nearest(&self, ends: &[usize], a: usize) -> Option<usize> {
        let e = ends[ends.partition_point(|&p| p <= a).checked_sub(1)?];
        (a - e <= HINT_WINDOW && !crosses_field(self.text, e, a)).then_some(e)
    }

    /// End of the nearest word before `a` that names a number that is not a phone.
    pub(super) fn neg(&self, a: usize) -> Option<usize> {
        self.nearest(self.cues.phone_negs(), a)
    }

    /// End of the nearest phone hint before `a`.
    pub(super) fn hint(&self, a: usize) -> Option<usize> {
        self.nearest(self.cues.phone_hints(), a)
    }

    /// A phone cue, or a near phone hint, stands before the number at `a`.
    pub(super) fn phone_led(&self, a: usize) -> bool {
        if self.cue(a).is_some_and(|c| c.is("PHONE")) {
            return true;
        }
        self.hint(a).is_some_and(|h| self.short_label_ok(h, a) && near(self.text, h, a))
    }

    /// A one-letter "T." hint counts only as a capital "T." that opens its clause, with nothing but a colon between
    /// it and the number ("T. 67123456", "T.: 29123456"); other hints always count.
    pub(super) fn short_label_ok(&self, h: usize, a: usize) -> bool {
        match self.cues.hint_label(h) {
            Some((HintLabel::Short, s)) => {
                self.text.ch(s) == 'T' && opens_clause(self.text, s) && COLON_GAP.find_exact(self.text, h, a).is_some()
            }
            _ => true,
        }
    }

    /// A "number" hint inside a process phrase ("Visa application number 4829173645", "Demande de passeport n°
    /// ..."): the number is the application's or booking's reference, so the hint does not point at a phone.
    pub(super) fn process_hint(&self, h: usize, a: usize) -> bool {
        let f = &self.cues.folded;
        let before_hint = words(f, h.saturating_sub(40), h);
        if let [.., before, last] = before_hint.as_slice() {
            if number_word(last) && PROC_WORD.is_full_match(before) {
                return !PLACE.is_full_match(before);
            }
        }
        if before_hint.last().is_some_and(|w| number_word(w)) {
            let next = words(f, h, a).into_iter().find(|w| !LINK_WORD.is_full_match(w));
            if next.is_some_and(|w| PROC_WORD.is_full_match(w) && !PLACE.is_full_match(w)) {
                return true;
            }
        }
        let Some(cue) = self.cues.before(a, CUE_WINDOW) else { return false };
        if cue.is(NEG)
            || cue.is("PHONE")
            || cue.is("UK_POSTCODE")
            || cue.end > h
            || crosses_field(self.text, cue.end, a)
        {
            return false;
        }
        let after = WORD.find(f, cue.end, a);
        process_head(f, cue, a) && !after.is_some_and(|w| PLACE.is_full_match(w.as_str(f)))
    }
}

fn words(f: &Text, a: usize, b: usize) -> Vec<&str> {
    WORD.find_all(f, a, b).iter().map(|w| w.as_str(f)).collect()
}

/// Only filler between a hint and the number: at most one longer word, no acronym, no other field label ("numero
/// on", "nummer is", "ring mig på"; not "Numéro ABCD :", "Registo Xyz:").
pub(super) fn near(text: &Text, h: usize, a: usize) -> bool {
    let gap = Text::new(text.sub(h, a));
    LONG_WORD.find_all(&gap, 0, gap.len()).len() <= 1
        && ACRONYM.find(&gap, 0, gap.len()).is_none()
        && LABEL_END.find(&gap, 0, gap.len()).is_none()
}

/// A "number" hint followed by what it is the number of ("numer rezerwacji 4918...", "número de pedido 51..."):
/// that noun names the number, so the hint does not point at a phone.
pub(super) fn number_of(f: &Text, h: usize, a: usize) -> bool {
    match NUM_STEM.find(f, h.saturating_sub(14), h) {
        Some(m) if m.end == h => {}
        _ => return false,
    }
    OF_NEXT.find_anchored(f, h, a).is_some_and(|n| split_ws(f.sub(n.end, a)).len() <= 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_check(s: &str, f: impl Fn(&PhoneCtx<'_>, usize) -> bool) -> bool {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        let a = s.chars().position(|c| c.is_ascii_digit()).unwrap();
        f(&PhoneCtx::new(&t, &cues, &[]), a)
    }

    /// A phone cue or a near hint before the first digit of `s`.
    fn led(s: &str) -> bool {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        let a = s.chars().position(|c| c.is_ascii_digit()).unwrap();
        PhoneCtx::new(&t, &cues, &[]).phone_led(a)
    }

    #[test]
    fn hints_before_the_number() {
        assert!(ctx_check("call me at 0612345678", |c, a| c.hint(a).is_some()));
        assert!(led("Telefon: 0612345678"));
        assert!(!led("Order 0612345678"));
        assert!(ctx_check("tracking number 0612345678", |c, a| c.neg(a).is_some()));
        // the hint window is 40 characters
        assert!(!ctx_check(&format!("call me{}0612345678", " ".repeat(41)), |c, a| c.hint(a).is_some()));
    }

    #[test]
    fn the_letterhead_t() {
        assert!(ctx_check("T. 67123456", |c, a| c.hint(a).is_some_and(|h| c.short_label_ok(h, a))));
        assert!(!ctx_check("see t. 67123456", |c, a| c.hint(a).is_some_and(|h| c.short_label_ok(h, a))));
    }

    #[test]
    fn process_hints() {
        assert!(ctx_check("Visa application number 4829173645", |c, a| c.process_hint(c.hint(a).unwrap(), a)));
        assert!(!ctx_check("my number 4829173645", |c, a| c.process_hint(c.hint(a).unwrap(), a)));
    }

    #[test]
    fn filler_between_hint_and_number() {
        let t = Text::new("numero ABCD : 0612 or nummer is 0612");
        assert!(!near(&t, 6, 14));
        assert!(near(&t, 28, 32));
        let f = Text::new("numer rezerwacji 4918273645");
        assert!(number_of(&f, 5, 17));
        let f = Text::new("numer 4918273645");
        assert!(!number_of(&f, 5, 6));
    }
}
