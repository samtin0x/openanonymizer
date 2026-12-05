//! Context cues: words near a value that name what it is (positive: a kind of personal identifier; `NEG`: a
//! non-personal object identifier).
//!
//! The tables (the per-language cue patterns, the merged per-first-character dispatch patterns) are rule files
//! (`rules/cues.toml`, `cue_dispatch.toml`, `cue_languages.toml`); this module holds the machinery: dispatch, the
//! merge of base and per-language cues, field keys, counted nouns and the lookups.

use crate::cues::dispatch::{Hints, CALL, ID_HINT, ID_NUMBER, NEW, REG_JOB, REG_OTHER, REG_STAFF};
use crate::cues::keys::key_cues;
use crate::cues::weak::{name_word_ok, weak_ok};
use crate::matching::{Rx, RxMatch};
use crate::rule;
use crate::text::chars;
use crate::text::fold::fold;
use crate::text::Text;
use openanonymizer_stdnum::Date;
use std::cell::OnceCell;
use std::sync::{Arc, LazyLock};

mod dispatch;
mod gate;
mod hints;
mod keys;
mod lexicon;
mod weak;

pub use dispatch::{warm_up, Dispatch};
pub use hints::{hint_after, HintLabel};
pub use lexicon::{CUES, SHAPE};
pub use weak::non_digits_removed;

pub const NEG: &str = "NEG";
/// A cue: a label word or phrase at `start..end` (code points of the folded text) and its kind (e.g. `IBAN`, `NEG`).
///
/// The fields are in tuple order, so the derived ordering sorts by start, then end, then kind.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cue {
    pub start: usize,
    pub end: usize,
    pub kind: Arc<str>,
}

impl Cue {
    #[must_use]
    pub fn new(start: usize, end: usize, kind: Arc<str>) -> Cue {
        Cue { start, end, kind }
    }

    /// Is this cue of kind `k`?
    #[must_use]
    pub fn is(&self, k: &str) -> bool {
        &*self.kind == k
    }
}

static BASE: LazyLock<Rx> = rule!("cues.rx");
static HAS_CYR: LazyLock<Rx> = rule!("cues.has_cyr");
static HAS_OTHER: LazyLock<Rx> = rule!("cues.has_other");
static CAMEL_HINT: LazyLock<Rx> = rule!("cues.camel_hint");
static COUNTED: LazyLock<Rx> = rule!("cues.counted");
static LABEL_OPEN: LazyLock<Rx> = rule!("cues.label_open");
static ID_LABEL: LazyLock<Rx> = rule!("cues.id_label");

/// A cue of at most this many characters right after a count (`cues.counted`, "3 id") counts things rather than
/// labelling a value, so it is dropped from a text with digits; a longer cue is kept.
const COUNTED_CUE_MAX_LEN: usize = 4;
/// How many characters before a cue the count is looked for: room for `cues.counted`'s up to four digits, the blank
/// after them and the boundary before them.
const COUNT_WINDOW: usize = 8;

/// The script family of a phrase: "other" for scripts from Hebrew (U+0590) on, "cyr" for Cyrillic, else "latin".
#[must_use]
pub fn script(p: &str) -> &'static str {
    if p.chars().any(|c| c as u32 >= 0x0590) {
        "other"
    } else if p.chars().any(|c| (0x0400..0x0530).contains(&(c as u32))) {
        "cyr"
    } else {
        "latin"
    }
}

#[derive(Debug)]
pub struct Cues {
    pub folded: Text,
    pub items: Vec<Cue>,
    pub starts: Vec<usize>,
    pub ends: Vec<usize>,
    strict: bool,
    pub today: Date,
    has_cyr: bool,
    has_other: bool,
    pub(crate) runs: OnceCell<Vec<(usize, usize)>>,
    id_hints: OnceCell<Vec<(usize, usize)>>,
    id_numbers: OnceCell<Vec<(usize, usize)>>,
    call_ends: OnceCell<Vec<usize>>,
    reg_negs: OnceCell<(Vec<usize>, Vec<usize>)>,
    reg_jobs: OnceCell<Vec<usize>>,
    phone_hint_items: OnceCell<Vec<(usize, usize)>>,
    phone_hint_ends: OnceCell<Vec<usize>>,
    phone_neg_ends: OnceCell<Vec<usize>>,
    categories: crate::detectors::Categories,
    /// The person analysis of the text, shared by the person, quasi-identifier and special-category finders.
    pub(crate) people: OnceCell<crate::detectors::person::Analysis>,
}

fn group_kind(m: &RxMatch) -> Arc<str> {
    let g = m.last_named_group().unwrap_or("");
    Arc::from(g.split("__").next().unwrap_or(g))
}

/// Merges the per-language cues into the base cues: a language cue replaces the base cues it strictly contains,
/// and of nested cues only the widest stays.
fn merge_language_cues(text: &Text, f: &Text, base: Vec<Cue>, language_cues: &[RxMatch], today: Date) -> Vec<Cue> {
    // the base cues are disjoint and in order (one non-overlapping scan): the ones a language cue overlaps are a
    // range found by binary search, and the ones it replaces are dropped at the end
    let base_ends: Vec<usize> = base.iter().map(|c| c.end).collect();
    let mut replaced = vec![false; base.len()];
    let mut items = vec![];
    for m in language_cues {
        let (s, e) = (m.start, m.end);
        let kind = group_kind(m);
        if !is_language_cue_kept(text, f, m, &kind, today) {
            continue;
        }
        let first = base_ends.partition_point(|&end| end <= s);
        let hit = first..first + base[first..].iter().take_while(|it| it.start < e).count();
        if !base[hit.clone()].iter().all(|h| s <= h.start && h.end <= e && h.end - h.start < e - s) {
            continue;
        }
        replaced[hit].fill(true);
        items.push(Cue::new(s, e, kind));
    }
    items.extend(base.into_iter().zip(replaced).filter(|(_, r)| !r).map(|(c, _)| c));
    items.sort();
    if items.len() > 1 {
        items = widest_of_nested(&items);
    }
    items
}

/// Whether a per-language cue counts: one in a script without word spaces, a negative cue, a cue whose word stands
/// on its own, or a phone abbreviation that ends a sentence-initial label.
fn is_language_cue_kept(text: &Text, f: &Text, m: &RxMatch, kind: &str, today: Date) -> bool {
    let (s, e) = (m.start, m.end);
    script(m.as_str(f)) == "other"
        || kind == NEG
        || weak_ok(text, f, s, e, today)
        || (kind == "PHONE"
            && f.ch(e - 1) == '.'
            && (chars::is_upper(text.ch(s)) || LABEL_OPEN.find(text, 0, s).is_some()))
}

/// The cues not nested in a wider earlier one, sorted.
fn widest_of_nested(items: &[Cue]) -> Vec<Cue> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut kept: Vec<Cue> = vec![];
    let mut widest: Option<(usize, usize)> = None;
    for it in sorted {
        if let Some((wa, wb)) = widest {
            if it.end <= wb && wb - wa > it.end - it.start {
                continue;
            }
        }
        if widest.is_none_or(|(_, wb)| it.end > wb) {
            widest = Some((it.start, it.end));
        }
        kept.push(it);
    }
    kept.sort();
    kept
}

/// Replaces the cues inside a field key (`card_last4`, `homeAddress`) by the key's own cue, if it has one.
fn apply_key_cues(text: &Text, items: &mut Vec<Cue>, today: Date) {
    for (ks, ke, s, e, kind) in key_cues(text, today) {
        items.retain(|it| !(it.start < ke && it.end > ks));
        if let Some(k) = kind {
            items.push(Cue::new(s, e, k));
        }
    }
    items.sort();
}

impl Cues {
    /// The cues of `text`; `strict` turns on the strict rule switches of the finders that read them.
    ///
    /// # Panics
    /// Never for any text: only if a base cue pattern of the rule files lost its named group, which the rule-file
    /// tests rule out.
    pub fn new(text: &Text, today: Date, strict: bool) -> Cues {
        let f = Text::new(&fold(text.as_str()));
        let mut items: Vec<Cue> = BASE
            .find_all(&f, 0, f.len())
            .iter()
            .filter(|m| name_word_ok(text, &f, m.start, m.end))
            .map(|m| {
                Cue::new(m.start, m.end, Arc::from(m.last_named_group().expect("every base cue is a named group")))
            })
            .collect();
        let has_cyr = HAS_CYR.find(&f, 0, f.len()).is_some();
        let has_other = HAS_OTHER.find(&f, 0, f.len()).is_some();
        let language_cues = NEW.find_all(&f, has_cyr, has_other);
        if !language_cues.is_empty() {
            items = merge_language_cues(text, &f, items, &language_cues, today);
        }
        if text.chars().contains(&'_') || CAMEL_HINT.find(text, 0, text.len()).is_some() {
            apply_key_cues(text, &mut items, today);
        }
        if !items.is_empty() && text.chars().iter().any(|&c| chars::is_digit(c)) {
            items.retain(|it| {
                &*it.kind == NEG
                    || it.end - it.start > COUNTED_CUE_MAX_LEN
                    || COUNTED.find(text, it.start.saturating_sub(COUNT_WINDOW), it.start).is_none()
            });
        }
        let ends = items.iter().map(|c| c.end).collect();
        let starts = items.iter().map(|c| c.start).collect();
        Cues {
            folded: f,
            items,
            starts,
            ends,
            strict,
            today,
            has_cyr,
            has_other,
            runs: OnceCell::new(),
            id_hints: OnceCell::new(),
            id_numbers: OnceCell::new(),
            call_ends: OnceCell::new(),
            reg_negs: OnceCell::new(),
            reg_jobs: OnceCell::new(),
            phone_hint_items: OnceCell::new(),
            phone_hint_ends: OnceCell::new(),
            phone_neg_ends: OnceCell::new(),
            categories: crate::detectors::Categories::default(),
            people: OnceCell::new(),
        }
    }

    /// The same cues for a redactor that runs the person finders `categories` say.
    #[must_use]
    pub fn with_categories(mut self, categories: crate::detectors::Categories) -> Cues {
        self.categories = categories;
        self
    }

    /// Which person finders run.
    pub fn categories(&self) -> crate::detectors::Categories {
        self.categories
    }

    /// Whether the text has characters of the scripts without word spaces (Hebrew and above).
    pub fn has_other(&self) -> bool {
        self.has_other
    }

    /// Whether the strict-mode rule switches are on.
    pub fn strict(&self) -> bool {
        self.strict
    }

    /// Nearest cue ending at or before `pos`, at most `window` characters away.
    pub fn before(&self, pos: usize, window: usize) -> Option<&Cue> {
        let i = self.ends.partition_point(|&p| p <= pos);
        if i == 0 {
            return None;
        }
        let it = &self.items[i - 1];
        if pos - self.ends[i - 1] <= window {
            Some(it)
        } else {
            None
        }
    }

    /// First cue starting at or after `pos`, at most `window` characters away.
    pub fn after(&self, pos: usize, window: usize) -> Option<&Cue> {
        let i = self.starts.partition_point(|&p| p < pos);
        let it = self.items.get(i)?;
        if it.start <= pos.saturating_add(window) {
            Some(it)
        } else {
            None
        }
    }

    /// Does any cue overlap [a, b)?
    pub fn covers(&self, a: usize, b: usize) -> bool {
        if b == 0 {
            return false;
        }
        let i = self.starts.partition_point(|&p| p < b);
        i > 0 && self.items[i - 1].end > a
    }

    fn ends_of(&self, h: &Hints) -> Vec<usize> {
        let f = &self.folded;
        let mut ends: Vec<usize> = h.find_all(f, self.has_cyr, self.has_other).iter().map(|m| m.end).collect();
        ends.sort_unstable();
        ends
    }

    /// End offsets of `REG_STAFF` and `REG_OTHER` words.
    pub fn reg_negs(&self) -> (&[usize], &[usize]) {
        let (staff, other) = self.reg_negs.get_or_init(|| (self.ends_of(&REG_STAFF), self.ends_of(&REG_OTHER)));
        (staff, other)
    }
    pub fn reg_jobs(&self) -> &[usize] {
        self.reg_jobs.get_or_init(|| self.ends_of(&REG_JOB))
    }
    pub fn call_verbs(&self) -> &[usize] {
        self.call_ends.get_or_init(|| self.ends_of(&CALL))
    }
    /// Spans of identity-verification phrases, generic record keys and bare 'ID:' labels.
    pub fn id_hints(&self) -> &[(usize, usize)] {
        self.id_hints.get_or_init(|| {
            let f = &self.folded;
            let mut spans: Vec<(usize, usize)> =
                ID_HINT.find_all(f, self.has_cyr, self.has_other).iter().map(|m| (m.start, m.end)).collect();
            spans.extend(ID_LABEL.find_all(f, 0, f.len()).iter().map(|m| (m.end - 3, m.end)));
            spans.sort_unstable();
            spans
        })
    }
    /// Spans of bare "identification number" labels.
    pub fn id_number_labels(&self) -> &[(usize, usize)] {
        self.id_numbers.get_or_init(|| {
            let f = &self.folded;
            // deliberately without the other-script table
            let mut spans: Vec<(usize, usize)> =
                ID_NUMBER.find_all(f, self.has_cyr, false).iter().map(|m| (m.start, m.end)).collect();
            spans.sort_unstable();
            spans
        })
    }
}
