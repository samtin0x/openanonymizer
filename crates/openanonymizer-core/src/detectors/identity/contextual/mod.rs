//! Cue-bound values: a value run that follows a cue of a personal-identifier kind takes that kind.

use crate::cues::{Cue, Cues, NEG, SHAPE};
use crate::detectors::identity::acronym::{acronym_gap_ok, acronym_key, acronym_retype, acronym_value_fits};
use crate::detectors::identity::binding::{blocked, call_between, crosses_field, names_other, own_label_before};
use crate::detectors::identity::contextual::cells::table_cells;
use crate::detectors::identity::contextual::labels::{id_number_label, series};
use crate::detectors::identity::contextual::lists::extend_lists;
use crate::detectors::identity::contextual::shape::{
    alnum_doc, alnum_label_value, context_shape_ok, lower_acronym, not_a_value,
};
use crate::detectors::identity::local::local_type;
use crate::detectors::identity::quantity::timestamp;
use crate::detectors::identity::registry::{self, Clock};
use crate::detectors::identity::runs::runs;
use crate::detectors::identity::{
    strip_separators, LazyRx, AFTER_WINDOW, CUE_WINDOW, DATE, LABEL_AFTER, NOT_ID_CUE, SENTENCE_END, TOKEN, UUID,
};
use crate::detectors::payment::card::cue_card;
use crate::detectors::Detector;
use crate::detectors::{Match, Reason, SpanIndex};
use crate::text::chars::{self, count_digits, is_alphanumeric, is_digit};
use crate::text::Text;
use crate::{rule, rx};
use openanonymizer_stdnum::custom as validators;

mod cells;
pub(crate) mod labels;
mod lists;
pub(crate) mod shape;

static PASSPORT_OF_THING: LazyRx = rule!("contextual.passport_of_thing");
static PASSPORT_ADJ: LazyRx = rule!("contextual.passport_adj");
static VAT_PREFIX: LazyRx = rx!(r"\A[A-Z]{2}", followed_by r"\d");
static LEET_CHARS: &str = "OoIlSZB";

/// The value runs of `text` bound to a cue, typed by it; `taken` holds the earlier findings.
pub fn contextual(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    if cues.items.is_empty() && cues.id_number_labels().is_empty() {
        return vec![];
    }
    let scan = Scan::new(text, cues, taken);
    let mut out: Vec<Match> = scan.candidates.iter().filter_map(|&(a, b)| scan.candidate(a, b)).collect();
    let listed = extend_lists(text, cues, &out, &scan.candidates, taken);
    out.extend(listed);
    out
}

/// What the cue before a candidate decides.
enum CueBefore {
    /// A negative cue: the candidate is not a personal identifier.
    Skip,
    /// A document series and number, found together.
    Series(Match),
    /// The cue, or `None` when there is none or it does not bind the candidate.
    Cue(Option<Cue>),
}

/// The state shared by the candidates of one text.
struct Scan<'t> {
    text: &'t Text,
    cues: &'t Cues,
    clock: Clock,
    /// The value runs, in text order.
    candidates: Vec<(usize, usize)>,
    /// Spans between a cue and a value that detach them: the candidates and the earlier findings, sorted.
    blockers: Vec<(usize, usize)>,
    /// Table cells with the cue of their column.
    table: Vec<(usize, usize, Cue)>,
    /// The registry-typed earlier findings, in their order in `taken`.
    registry_matches: Vec<&'t Match>,
    registry_spans: SpanIndex,
    /// The positions in `registry_matches`, by start: the ones inside a candidate are a short range.
    registry_by_start: Vec<(usize, usize)>,
}

impl<'t> Scan<'t> {
    fn new(text: &'t Text, cues: &'t Cues, taken: &'t [Match]) -> Self {
        let candidates = runs(text, cues);
        let mut blockers: Vec<(usize, usize)> =
            candidates.iter().copied().chain(taken.iter().map(|t| (t.start, t.end))).collect();
        blockers.sort_unstable();
        let table = if text.chars().contains(&'\n') { table_cells(text, cues) } else { vec![] };
        let registry_matches: Vec<&Match> = taken.iter().filter(|t| registry::TYPES.contains(&t.kind)).collect();
        let registry_spans = SpanIndex::new(registry_matches.iter().map(|t| (t.start, t.end)));
        let mut registry_by_start: Vec<(usize, usize)> =
            registry_matches.iter().enumerate().map(|(i, t)| (t.start, i)).collect();
        registry_by_start.sort_unstable();
        Scan {
            text,
            cues,
            clock: Clock { today: cues.today },
            candidates,
            blockers,
            table,
            registry_matches,
            registry_spans,
            registry_by_start,
        }
    }

    /// The finding for the candidate `a..b`, if a cue binds it and it has the shape of a value of the cue's kind.
    fn candidate(&self, a: usize, b: usize) -> Option<Match> {
        let text = self.text;
        if let Some(label) = id_number_label(self.cues, a) {
            if alnum_label_value(text, self.cues, &label, a, b, &self.clock) {
                return Some(Match::new(
                    a,
                    b,
                    "NATIONAL_ID",
                    strip_separators(text.sub(a, b)).to_uppercase(),
                    Reason::Context,
                ));
            }
        }
        let cue = match self.cue_before(a, b) {
            CueBefore::Skip => return None,
            CueBefore::Series(found) => return Some(found),
            CueBefore::Cue(Some(cue)) => cue,
            CueBefore::Cue(None) => self.cue_elsewhere(a, b)?,
        };
        let seg = text.sub(a, b);
        if !self.has_value_shape(&cue, a, b, seg) {
            return None;
        }
        let value = (validators::deleet(&strip_separators(seg))).to_uppercase();
        let kind = self.kind_of(&cue, a, b, seg, &value)?;
        Some(Match::new(a, b, kind, value, Reason::Context))
    }

    /// The cue before the candidate, unless it lies across a field boundary, belongs to another object or is
    /// separated from the candidate.
    fn cue_before(&self, a: usize, b: usize) -> CueBefore {
        let (text, cues, f) = (self.text, self.cues, &self.cues.folded);
        let Some(cue) = cues.before(a, CUE_WINDOW).filter(|c| !crosses_field(text, c.end, a)) else {
            return CueBefore::Cue(None);
        };
        if cue.is(NEG) {
            return CueBefore::Skip;
        }
        if let Some(found) = series(text, cues, cue, a, b) {
            let (ss, se) = found.named("ser").expect("the series rule always captures the series");
            let value = text.sub(ss, se).to_uppercase() + text.sub(a, b);
            return CueBefore::Series(Match::new(ss, b, cue.kind.to_string(), value, Reason::Context));
        }
        let detached = !acronym_gap_ok(text, f, cue, a, Some(b), cues)
            || (cue.is("PASSPORT")
                && (PASSPORT_OF_THING.find_anchored(f, cue.end, f.len()).is_some()
                    || PASSPORT_ADJ.find(f, cue.start.saturating_sub(24), cue.start).is_some()))
            || (!cue.is("PHONE") && (call_between(cues, cue.end, a) || names_other(text, f, cue, a)))
            || blocked(&self.blockers, cue.end, a);
        CueBefore::Cue((!detached).then(|| cue.clone()))
    }

    /// With no cue before it: the cue of the candidate's table column, else a cue right after it. `None` skips
    /// the candidate.
    fn cue_elsewhere(&self, a: usize, b: usize) -> Option<Cue> {
        let f = &self.cues.folded;
        if let Some(cue) = self.table.iter().find(|(x, y, _)| *x <= a && b <= *y).map(|t| &t.2) {
            if cue.is(NEG) {
                return None;
            }
            if acronym_value_fits(self.text, f, cue, a, Some(b)) {
                return Some(cue.clone());
            }
        }
        self.cue_after(a, b)
    }

    /// A cue right after the candidate, in the same sentence and field, that is not a label of what follows it.
    fn cue_after(&self, a: usize, b: usize) -> Option<Cue> {
        let (text, f) = (self.text, &self.cues.folded);
        let cue = self.cues.after(b, AFTER_WINDOW)?;
        let unbound = cue.is(NEG)
            || SENTENCE_END.find(text, b, cue.start).is_some()
            || LABEL_AFTER.find_anchored(text, cue.end, text.len()).is_some()
            || crosses_field(text, b, cue.start)
            || !acronym_value_fits(text, f, cue, a, Some(b))
            || blocked(&self.blockers, b, cue.start)
            || lower_acronym(text.sub(cue.start, cue.end))
            || own_label_before(f, a);
        (!unbound).then(|| cue.clone())
    }

    /// Whether `seg`, the candidate `a..b`, has enough characters and digits for the cue's kind and is not a date,
    /// a timestamp, a UUID or another kind of value.
    fn has_value_shape(&self, cue: &Cue, a: usize, b: usize, seg: &str) -> bool {
        let (text, f) = (self.text, &self.cues.folded);
        let seg_chars = text.slice(a, b);
        let alnum = seg_chars.iter().filter(|&&c| is_alphanumeric(c)).count();
        let digits = digits_with_lookalikes(seg, seg_chars);
        let mut need = *SHAPE.get(&*cue.kind).unwrap_or(&(6, 4));
        if digits < need.1 && alnum_doc(f, cue, a, seg, digits) {
            need = (8, 2);
        }
        alnum >= need.0
            && digits >= need.1
            && !DATE.is_full_match(seg)
            && !timestamp(text, a, b)
            && !UUID.is_full_match(seg)
            && !not_a_value(text, self.cues, &cue.kind, a, b, seg)
            && context_shape_ok(text, f, cue, (a, b), digits, &self.registry_spans, &self.clock)
    }

    /// The type of the finding: the cue's kind, refined by a registry finding inside the candidate, an acronym
    /// label or, for a card, the card's issuer. `None` when a card cue's value is not a card number.
    fn kind_of(&self, cue: &Cue, a: usize, b: usize, seg: &str, value: &str) -> Option<String> {
        let (text, cues, f) = (self.text, self.cues, &self.cues.folded);
        let mut kind = cue.kind.to_string();
        if !NOT_ID_CUE.contains(&kind) {
            if let Some(found) = self.first_registry_match(a, b) {
                kind = local_type(f, Some(cue), &found.value, &found.kind, cues);
            }
        }
        let key = acronym_key(text, f, cue);
        let check_digits: String =
            validators::deleet(&VAT_PREFIX.replace_all(&strip_separators(seg).to_uppercase(), ""))
                .chars()
                .filter(|&c| is_digit(c))
                .collect();
        if let Some(retyped) = acronym_retype(key.as_deref(), &check_digits, cues.today) {
            kind = retyped;
        }
        if kind == "CARD" && chars::all_digits(value.chars()) {
            kind = cue_card(f, cue, a, value)?.to_string();
        }
        Some(kind)
    }

    /// The first registry finding inside `a..b`, in the order of `taken`.
    fn first_registry_match(&self, a: usize, b: usize) -> Option<&'t Match> {
        let from = self.registry_by_start.partition_point(|&(s, _)| s < a);
        self.registry_by_start[from..]
            .iter()
            .take_while(|&&(s, _)| s <= b)
            .map(|&(_, i)| i)
            .filter(|&i| self.registry_matches[i].end <= b)
            .min()
            .map(|i| self.registry_matches[i])
    }
}

/// The digits of a value, counting the look-alike letters (`O` for 0, `l` for 1, ...) in tokens that have a digit.
fn digits_with_lookalikes(seg: &str, seg_chars: &[char]) -> usize {
    let mut digits = count_digits(seg_chars);
    if digits >= 2 {
        let st = Text::new(seg);
        for tok in TOKEN.find_all(&st, 0, st.len()) {
            let token = st.slice(tok.start, tok.end);
            if token.iter().any(|&x| is_digit(x)) {
                digits += token.iter().filter(|&&c| LEET_CHARS.contains(c)).count();
            }
        }
    }
    digits
}

/// Cue-bound values ([`contextual`]).
#[derive(Debug)]
pub struct Contextual;

impl Detector for Contextual {
    fn name(&self) -> &'static str {
        "contextual"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        contextual(text, cues, taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::identity::tests::run;

    #[test]
    fn contextual_values_take_their_cue_type() {
        let got = run(|t, c| contextual(t, c, &[]), "passport number X7402918");
        assert_eq!(got, [(16, 24, "PASSPORT".to_owned(), "X7402918".to_owned(), Reason::Context)]);
        assert!(run(|t, c| contextual(t, c, &[]), "the number X7402918").is_empty(), "no cue");
    }
}
