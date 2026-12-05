//! Phone hints: weak words before a number that point at a phone ("number", "call", "SMS", "联系"), the words that
//! name a number that is not one (account, tracking, policy...), and what a hint says about the number: whether it
//! is a verb of calling, a "my number" label, and which numbering plans its language uses.

use super::dispatch::{PHONE_HINT, PHONE_NEG};
use super::Cues;
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::Text;
use std::collections::HashMap;
use std::sync::LazyLock;

static CONTACT_VERB: LazyLock<Rx> = rule!("phone.contact_verb");
static OWN: LazyLock<Rx> = rule!("phone.own_rx");
static MOBILE_ABBR: LazyLock<Rx> = rule!("phone.mobile_abbr_rx");
static SHORT_ABBR: LazyLock<Rx> = rule!("phone.short_abbr_rx");
static HINT_AFTER: LazyLock<Rx> = rule!("phone.rx_hint_after");
static HINT_AFTER_CJK: LazyLock<Rx> = rule!("phone.rx_hint_after_cjk");

/// Hint language -> the numbering plans (region codes) where it is spoken.
static HINT_REGIONS: LazyLock<HashMap<String, Vec<String>>> = LazyLock::new(|| rules::words("phone.hint_regions"));

/// Hint language -> the pattern of its hint words.
static HINT_LANGUAGES: LazyLock<Vec<(String, Rx)>> = LazyLock::new(|| {
    let table = rules::file("phone").table["hint_language"].as_table().expect("phone.hint_language is a table");
    table
        .iter()
        .map(|(lang, spec)| {
            let spec = spec.clone().try_into().unwrap_or_else(|e| panic!("phone.hint_language.{lang}: {e}"));
            (lang.clone(), crate::observe::in_family("phone hints", || Rx::from_spec(&spec)))
        })
        .collect()
});

/// Compile the patterns of the hint languages now: they are only reached through a hint word next to a number,
/// which the warm-up texts cannot cover for every language.
pub(super) fn warm_up() {
    let probe = Text::new("x");
    for (_, rx) in HINT_LANGUAGES.iter() {
        let _ = rx.find_exact(&probe, 0, probe.len());
    }
}

/// A phone hint that is a label of its own kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLabel {
    /// a possessive "my number" phrase ("moje číslo", "mano numeris", "mit nummer")
    Own,
    /// a short mobile label ("mob", "kom.")
    Mobile,
    /// the one-letter "T." of letterheads
    Short,
}

/// The plans of every hint language whose word list matches all of `word` (folded).
fn word_regions(word: &str) -> Vec<&'static str> {
    let w = Text::new(word);
    let mut out: Vec<&'static str> = vec![];
    for (lang, rx) in HINT_LANGUAGES.iter() {
        if rx.find_exact(&w, 0, w.len()).is_none() {
            continue;
        }
        for r in HINT_REGIONS.get(lang).into_iter().flatten() {
            if !out.contains(&r.as_str()) {
                out.push(r);
            }
        }
    }
    out
}

/// The plans of a postposed phone word right after offset `b` of the folded text `f` (Hungarian "... 2241
/// számon", Turkish "... ara", Japanese "...までお電話"), or none.
pub fn hint_after(f: &Text, b: usize) -> Vec<&'static str> {
    let m = HINT_AFTER.find_anchored(f, b, f.len()).or_else(|| HINT_AFTER_CJK.find_anchored(f, b, f.len()));
    m.and_then(|m| m.last_named_group().map(str::to_owned))
        .and_then(|lang| HINT_REGIONS.get(&lang))
        .map(|rs| rs.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

impl Cues {
    /// (end, start) of the phone hints, sorted.
    fn phone_hint_items(&self) -> &[(usize, usize)] {
        self.phone_hint_items.get_or_init(|| {
            let mut v: Vec<(usize, usize)> = PHONE_HINT
                .find_all(&self.folded, self.has_cyr, self.has_other)
                .iter()
                .map(|m| (m.end, m.start))
                .collect();
            v.sort_unstable();
            v
        })
    }

    /// The folded text of the phone hint ending at `end`, with its start.
    fn hint_at(&self, end: usize) -> Option<(usize, &str)> {
        let items = self.phone_hint_items();
        let i = items.partition_point(|&(e, _)| e < end);
        items.get(i).filter(|&&(e, _)| e == end).map(|&(_, s)| (s, self.folded.sub(s, end)))
    }

    /// End offsets of the phone hints, sorted.
    pub fn phone_hints(&self) -> &[usize] {
        self.phone_hint_ends.get_or_init(|| self.phone_hint_items().iter().map(|&(e, _)| e).collect())
    }

    /// End offsets of the words that name a number that is not a phone, sorted.
    pub fn phone_negs(&self) -> &[usize] {
        self.phone_neg_ends.get_or_init(|| self.ends_of(&PHONE_NEG))
    }

    /// Is the phone hint ending at `end` a verb of calling or reaching someone ("call me at", "ring på")?
    pub fn hint_is_verb(&self, end: usize) -> bool {
        self.hint_at(end).is_some_and(|(_, w)| CONTACT_VERB.is_full_match(w))
    }

    /// The label kind of the phone hint ending at `end`, with the hint's start.
    pub fn hint_label(&self, end: usize) -> Option<(HintLabel, usize)> {
        let (s, w) = self.hint_at(end)?;
        let kind = if OWN.is_full_match(w) {
            HintLabel::Own
        } else if MOBILE_ABBR.is_full_match(w) {
            HintLabel::Mobile
        } else if SHORT_ABBR.is_full_match(w) {
            HintLabel::Short
        } else {
            return None;
        };
        Some((kind, s))
    }

    /// The numbering plans of the language(s) of the phone hint ending at `end` (none if no hint ends there).
    pub fn hint_regions(&self, end: usize) -> Vec<&'static str> {
        self.hint_at(end).map(|(_, w)| word_regions(w)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cues(s: &str) -> Cues {
        Cues::new(&Text::new(s), (2026, 1, 15), false)
    }

    #[test]
    fn hints_and_what_they_say() {
        let c = cues("ring mig på 41234567 or zadzwoń pod numer 512345678");
        let ends = c.phone_hints().to_vec();
        assert_eq!(ends.len(), 3, "{ends:?}");
        let ring = ends[0];
        assert!(c.hint_is_verb(ring));
        assert!(c.hint_regions(ring).contains(&"DK"));
        let numer = ends[2];
        assert!(!c.hint_is_verb(numer));
        let regions = c.hint_regions(numer);
        assert!(regions.contains(&"PL") && regions.contains(&"LT"), "{regions:?}");
        assert!(c.hint_regions(ring + 1).is_empty());
    }

    #[test]
    fn label_hints() {
        let c = cues("Mano numeris 61248273, mob 28473615, T. 67123456");
        let kinds: Vec<HintLabel> = c.phone_hints().iter().filter_map(|&e| c.hint_label(e)).map(|l| l.0).collect();
        assert_eq!(kinds, [HintLabel::Own, HintLabel::Mobile, HintLabel::Short]);
    }

    #[test]
    fn negative_words() {
        let c = cues("tracking number 4821-7730-1956, account 48203917");
        assert_eq!(c.phone_negs().len(), 2, "{:?}", c.phone_negs());
    }

    #[test]
    fn postposed_hints() {
        let f = Text::new("hivjon a 06 20 123 4567 szamon");
        assert_eq!(hint_after(&f, 23), ["HU"]);
        assert!(hint_after(&f, 22).is_empty());
        let f = Text::new("0352847193までお電話ください");
        assert_eq!(hint_after(&f, 10), ["JP"]);
    }
}
