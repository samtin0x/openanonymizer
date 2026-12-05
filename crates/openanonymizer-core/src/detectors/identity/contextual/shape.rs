//! The shape checks of a cue-bound value: what a value of the cue's kind may and may not look like.

use crate::cues::{Cue, Cues};
use crate::detectors::identity::quantity::{named_after, quantity_after, round_count};
use crate::detectors::identity::registry::Clock;
use crate::detectors::identity::{LazyRx, LazySet, ALNUM_DOCS, DOC_KINDS, DOC_TOKEN, TIGHT, UUID};
use crate::detectors::SpanIndex;
use crate::rules;
use crate::text::chars::{self, count_digits, is_alphabetic, is_alphanumeric};
use crate::text::Text;
use crate::{rule, rx};
use std::sync::LazyLock;

static ISO_BASIC: LazyRx = rule!("contextual.iso_basic");
static DMY_SPACED: LazyRx = rule!("contextual.dmy_spaced");
static HOURS_RANGE: LazyRx = rule!("contextual.hours_range");
static REF_YEAR: LazyRx = rule!("contextual.ref_year");
static HEX: LazyRx = rule!("contextual.hex");
static IFSC: LazyRx = rule!("contextual.ifsc");
static MASK_CH: LazyRx = rule!("contextual.mask_ch");
static NUMBER_WORD: LazyRx = rule!("contextual.number_word");
static GENERIC_LICENCE: LazyRx = rule!("contextual.generic_licence");
static DRIVING: LazyRx = rule!("contextual.driving");
static PROFESSION: LazyRx = rule!("contextual.profession");
static SOFTWARE: LazyRx = rule!("contextual.software");
static PERMIT_OTHER: LazyRx = rule!("contextual.permit_other");
static PROFESSIONAL: LazyRx = rule!("contextual.professional");
static LEET_DIGIT: LazyRx = rule!("contextual.leet_digit");
static COORD: LazyRx = rule!("contextual.coord");
static DOTTED: LazyRx = rule!("contextual.dotted");
static YEAR_REF: LazyRx = rule!("contextual.year_ref");
static DEVICE_IDS: LazyRx = rule!("contextual.device_ids");
static LABELLED_DATE: LazyRx = rule!("contextual.labelled_date");
static FILE_NO: LazyRx = rule!("contextual.file_no");
static CODE_YEAR: LazyRx = rule!("contextual.code_year");
static EU_116: LazyRx = rule!("contextual.eu_116");
static MONEY: LazyRx = rule!("contextual.money");
static MONEY_BEFORE: LazyRx = rule!("contextual.money_before");
static ID_VALUE_END: LazyRx = rule!("contextual.id_value_end");
static KOREAN_PREV: LazyRx = rx!(r"[가-힣]_?", followed_by r"\n?\z");
static UK_POSTCODE_BAD: LazyRx = rx!(r"[\-_]|[a-z]{2}");
static LETTERS2: LazyRx = rx!(r"[^[^\p{L}\p{N}_]\p{Nd}_]{2}");
static PASS_WORDS: LazySet = set!("contextual.pass_words");
static LOWER_ACRONYMS: LazySet = set!("contextual.lower_acronyms");

/// An opening-hours range ("0930-1830"): two times of day, the first one earlier.
pub(crate) fn hours_range(seg: &str) -> bool {
    let t = Text::new(seg);
    match HOURS_RANGE.find_exact(&t, 0, t.len()) {
        Some(found) => {
            let g = |k: usize| found.group(k).map(|(a, b)| t.sub(a, b).to_string()).unwrap_or_default();
            let x = chars::parse_decimal(&(g(1) + &g(2))).unwrap_or(0);
            let y = chars::parse_decimal(&(g(3) + &g(4))).unwrap_or(0);
            x < y
        }
        None => false,
    }
}

fn in_uuid(text: &Text, a: usize, b: usize) -> bool {
    UUID.find_all(text, a.saturating_sub(40), (b + 40).min(text.len())).iter().any(|m| m.start <= a && b <= m.end)
}

fn dotted_phone(seg: &str) -> bool {
    let s = seg.trim_start_matches('+');
    let groups: Vec<&str> = s.split('.').collect();
    let total: usize = groups.iter().map(|g| g.chars().count()).sum();
    if groups.iter().any(|g| g.chars().count() < 2) || !(8..=15).contains(&total) {
        return false;
    }
    !(groups.len() == 4 && groups.iter().all(|g| g.chars().count() <= 3))
}

/// Whether the value at `span` (code points) has the shape of a value of its cue's kind and is not a date stamp,
/// a file number, part of a UUID or another kind's number.
pub(crate) fn context_shape_ok(
    text: &Text,
    f: &Text,
    cue: &Cue,
    span: (usize, usize),
    digits: usize,
    taken: &SpanIndex,
    clock: &Clock,
) -> bool {
    let (a, b) = span;
    let kind = &*cue.kind;
    let seg = text.sub(a, b);
    let cue_text = f.sub(cue.start, cue.end);
    if clock.date_stamp(seg) && !taken.covers(a, b) {
        return false;
    }
    if FILE_NO.is_full_match(seg)
        || LABELLED_DATE.is_full_match(seg)
        || text.sub(a.saturating_sub(1), b + 1).contains('-') && in_uuid(text, a, b)
    {
        return false;
    }
    if kind == "IBAN" {
        return digits >= 8 && !HEX.is_match_at_start(seg) && !IFSC.is_full_match(seg);
    }
    if kind == "CARD" {
        return !REF_YEAR.is_match_at_start(seg)
            && (digits >= 12
                || MASK_CH.is_match_str(seg)
                || NUMBER_WORD.is_match_str(f.sub(cue.start.saturating_sub(12), cue.end + 14)));
    }
    if kind == "PASSPORT" && PASS_WORDS.contains(cue_text.split(' ').next().unwrap_or("")) {
        return seg.chars().filter(|&c| is_alphanumeric(c)).count() >= 7;
    }
    if kind == "DRIVER_LICENSE" && GENERIC_LICENCE.is_match_at_start(cue_text) {
        return is_driving_licence(text, f, cue, b);
    }
    if kind == "SOCIAL_SECURITY" && (cue_text == "nis" || cue_text == "niss") && digits < 9 {
        return false;
    }
    if kind == "CO_CEDULA" {
        return PROFESSIONAL.find_anchored(f, cue.end, f.len()).is_none();
    }
    let plain = LEET_DIGIT.replace_all(seg, "0");
    if kind == "UK_POSTCODE" {
        let alnum = seg.chars().filter(|&c| is_alphanumeric(c)).count();
        return alnum <= 8 && seg.chars().any(is_alphabetic) && !UK_POSTCODE_BAD.is_match_str(&plain);
    }
    if CODE_YEAR.is_full_match(seg) {
        return false;
    }
    if kind == "PHONE" {
        return has_phone_shape(f, a, seg, &plain);
    }
    true
}

/// Whether a generic licence word ("licence", "permit") names a driving licence here: no other permit after it,
/// and a driving word near it, or no profession or software licence around it.
fn is_driving_licence(text: &Text, f: &Text, cue: &Cue, b: usize) -> bool {
    if PERMIT_OTHER.find(f, cue.end, (b + 40).min(f.len())).is_some() {
        return false;
    }
    if DRIVING.is_match_str(f.sub(cue.start.saturating_sub(60), cue.end + 20)) {
        return true;
    }
    let prev = text.sub(cue.start.saturating_sub(2), cue.start);
    !KOREAN_PREV.is_match_str(prev)
        && !PROFESSION.is_match_str(f.sub(cue.start.saturating_sub(120), cue.end + 60))
        && !SOFTWARE.is_match_str(f.sub(cue.start.saturating_sub(60), cue.end + 60))
}

/// Whether a value after a phone cue looks like a phone number rather than a code, a hex string, coordinates, a
/// dotted version or address, a year reference, a 116 helpline or a device identifier.
fn has_phone_shape(f: &Text, a: usize, seg: &str, plain: &str) -> bool {
    !(LETTERS2.is_match_str(plain)
        || HEX.is_match_at_start(seg)
        || COORD.is_full_match(seg)
        || DOTTED.is_full_match(seg) && !dotted_phone(seg)
        || YEAR_REF.is_full_match(seg)
        || EU_116.is_full_match(seg))
        && !DEVICE_IDS.is_match_str(f.sub(a.saturating_sub(25), a))
}

pub(crate) fn lower_acronym(cue_text: &str) -> bool {
    LOWER_ACRONYMS.contains(&cue_text.replace('.', ""))
}

fn money(text: &Text, a: usize, seg: &str) -> bool {
    MONEY.is_full_match(seg) || MONEY_BEFORE.find(text, a.saturating_sub(5), a).is_some()
}

pub(crate) fn not_a_value(text: &Text, cues: &Cues, cue_kind: &str, a: usize, b: usize, seg: &str) -> bool {
    if quantity_after(&cues.folded, b)
        || ISO_BASIC.is_full_match(seg)
        || hours_range(seg)
        || DMY_SPACED.is_full_match(seg)
        || named_after(text, cues, b)
        || money(text, a, seg)
    {
        return true;
    }
    round_count(seg) && (cue_kind != "PHONE" || chars::all_digits(seg.chars()))
}

fn tight(f: &Text, cue: &Cue, a: usize) -> bool {
    DOC_KINDS.contains(&*cue.kind) && a >= cue.end && a - cue.end <= 40 && TIGHT.find_exact(f, cue.end, a).is_some()
}

pub(crate) fn alnum_doc(f: &Text, cue: &Cue, a: usize, seg: &str, digits: usize) -> bool {
    if !ALNUM_DOCS.contains(&*cue.kind)
        || digits < 2
        || cue.end > a
        || !DOC_TOKEN.is_full_match(seg)
        || !tight(f, cue, a)
    {
        return false;
    }
    !(cue.is("DRIVER_LICENSE")
        && GENERIC_LICENCE.is_match_at_start(f.sub(cue.start, cue.end))
        && !DRIVING.is_match_str(f.sub(cue.start.saturating_sub(60), cue.end + 20)))
}

pub(crate) fn alnum_label_value(text: &Text, cues: &Cues, lab: &Cue, a: usize, b: usize, clock: &Clock) -> bool {
    let seg = text.sub(a, b);
    DOC_TOKEN.is_full_match(seg)
        && count_digits(text.slice(a, b)) >= 2
        && ID_VALUE_END.find_anchored(&cues.folded, b, cues.folded.len()).is_some()
        && !not_a_value(text, cues, &lab.kind, a, b, seg)
        && context_shape_ok(text, &cues.folded, lab, (a, b), 2, &SpanIndex::default(), clock)
}
