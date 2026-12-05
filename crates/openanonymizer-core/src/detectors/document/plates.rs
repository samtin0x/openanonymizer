//! Registration plates after a plate label or a vehicle word, or before a postfix label ("34 K 2058 plakalı").
use super::{negative_context, plate_value, PLATE_LABEL};
use crate::detectors::{GrowingSpans, LengthIndex, Match, Reason};
use crate::matching::{Lexicon, RuleSpec, Rx};
use crate::rules;
use crate::text::chars::{is_alphanumeric, is_decimal, is_digit};
use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

/// A national plate layout.
struct Layout {
    country: String,
    rx: Rx,
}

/// The national layouts, in the order they are tried.
static LAYOUTS: LazyLock<Vec<Layout>> = LazyLock::new(|| {
    let rows = rules::file("document").table["plate"].as_array().expect("[[plate]] layouts");
    rows.iter()
        .map(|row| {
            let country = row["country"].as_str().expect("a country code").to_owned();
            let spec: RuleSpec = row["rule"].clone().try_into().unwrap_or_else(|e| panic!("plate {country}: {e}"));
            crate::observe::in_family("module rules", || Layout { rx: Rx::from_spec(&spec), country })
        })
        .collect()
});
/// Short or generic layouts, tried only after a plate label.
static LOOSE: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("document.loose_layouts"));
/// The short layouts a vehicle noun may be followed by ("bílinn KRT58", "auto ZP-3316").
static SHORT_AFTER_VEHICLE: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("document.short_after_vehicle"));
/// A vehicle: the plate may follow a make and model.
static VEHICLE: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.vehicle"));
/// A reference, booking or model word between the cue and the value names another number.
static REFERENCE: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("document.ref"));
/// A postfix plate label.
static AFTER: LazyLock<Rx> = crate::rule!("document.plate_after");
/// The end of the cue's clause.
static GAP_STOP: LazyLock<Rx> = crate::rule!("document.gap_stop");
static LABEL_COLON: LazyLock<Rx> = crate::rule!("document.label_colon");
/// A gap of non-digits around a number sign ("Kennzeichen Nr. M-AB 12").
static GAP_NUMBER_WORD: LazyLock<Rx> = crate::rule!("document.gap_number_word");
/// What makes "registration" a vehicle's ("car registration", "registration number").
static REGISTRATION_CTX: LazyLock<Rx> = crate::rule!("document.registration_ctx");

/// A plate label or a vehicle word in the folded text.
struct Cue {
    start: usize,
    end: usize,
    label: bool,
}

pub(super) fn find(text: &Text, folded: &Text, found: &[Match]) -> Vec<Match> {
    let n = folded.len();
    let mut cues: Vec<Cue> =
        PLATE_LABEL.find_all(folded, 0, n).iter().map(|m| Cue { start: m.start, end: m.end, label: true }).collect();
    cues.extend(VEHICLE.find_all(folded, 0, n).iter().map(|m| Cue { start: m.start, end: m.end, label: false }));
    cues.sort_by_key(|c| (c.start, c.end, c.label));
    let found = LengthIndex::new(found.iter().map(|m| (m.start, m.end)));
    let mut added = GrowingSpans::default();
    let mut out: Vec<Match> = vec![];
    for cue in &cues {
        let Some((a, b)) = plate_after_cue(text, folded, cue) else { continue };
        // a plate overlapping a match found before is dropped, unless every overlapped match is shorter
        if negative_context(text, folded, a, b) || found.overlaps_at_least(a, b, b - a) {
            continue;
        }
        added.insert(a, b);
        out.push(Match::new(a, b, "LICENSE_PLATE", plate_value(text.sub(a, b)), Reason::Context));
    }
    let s = folded.as_str();
    if s.contains("plaka") || ["ナンバー", "번호판", "号牌"].iter().any(|w| text.as_str().contains(w)) {
        for m in AFTER.find_all(folded, 0, n) {
            let Some((a, b)) = plate_ending_at(text, m.start) else { continue };
            if !negative_context(text, folded, a, b) && !found.overlaps(a, b) && !added.overlaps(a, b) {
                added.insert(a, b);
                out.push(Match::new(a, b, "LICENSE_PLATE", plate_value(text.sub(a, b)), Reason::Context));
            }
        }
    }
    out
}

/// The plate a cue introduces: a national layout within a short gap, with no other number, reference or model in
/// between.
fn plate_after_cue(text: &Text, folded: &Text, cue: &Cue) -> Option<(usize, usize)> {
    let (s, e) = (cue.start, cue.end);
    let joined = |i: usize| matches!(text.ch(i), '-' | '_' | '/');
    if s > 0 && joined(s - 1) || e < text.len() && joined(e) {
        return None; // part of a code ("QX-PART-310")
    }
    let mut lim = e + if cue.label { 34 } else { 46 };
    let stop = GAP_STOP.find(text, e, e + 72).map(|m| m.start);
    if cue.label {
        // a label, a short gap and a colon: "Kenteken van de aangemelde auto: KPV-38-T"
        if let Some(colon) = LABEL_COLON.find(text, e, stop.unwrap_or(e + 72)) {
            if colon.end > lim {
                lim = colon.end + 1;
            }
        }
    }
    if let Some(stop) = stop {
        lim = lim.min(stop);
    }
    let mut hit = plate_at(text, e, (e + 1).max(lim), cue.label, None);
    if hit.is_none() && !cue.label {
        // a short national layout right after a vehicle noun
        hit = plate_at(text, e, (e + 1).max(lim).min(e + 16), true, Some(&SHORT_AFTER_VEHICLE));
    }
    let (a, b) = hit?;
    let gap = text.sub(e, a);
    let gap_has_digit = gap.chars().any(is_decimal);
    if cue.label && gap_has_digit && GAP_NUMBER_WORD.find_exact(text, e, a).is_none() {
        return None; // another number stands between the label and the value
    }
    if !cue.label && gap_has_digit {
        return None; // "Golf 1.6 TDI 105": a model, an engine
    }
    if REFERENCE.is_match_in(folded, e, a) {
        return None; // "car rental booking ref ABC1234": another reference stands between
    }
    let word = folded.sub(s, e);
    if (word == "registration" || word == "registracija")
        && REGISTRATION_CTX.find(folded, s.saturating_sub(40), a).is_none()
    {
        return None; // "registration" alone is also a company's or an event's
    }
    Some((a, b))
}

/// The first plate-shaped value starting in `a..b` (the longest one at that start). `loose`: also the short and
/// generic layouts; `only`: just these layouts.
pub(super) fn plate_at(
    text: &Text,
    a: usize,
    b: usize,
    loose: bool,
    only: Option<&HashSet<String>>,
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for layout in LAYOUTS.iter() {
        if LOOSE.contains(&layout.country) && !loose || only.is_some_and(|o| !o.contains(&layout.country)) {
            continue;
        }
        let Some(m) = layout.rx.find(text, a, b + 14) else { continue };
        if m.start >= b || !plate_shaped(text.slice(m.start, m.end), &layout.country) {
            continue;
        }
        if best.is_none_or(|(s, e)| m.start < s || m.start == s && m.end > e) {
            best = Some((m.start, m.end));
        }
    }
    best
}

/// A digit, three letters or digits, and not only digits (except an Israeli plate).
fn plate_shaped(v: &[char], country: &str) -> bool {
    v.iter().any(|&c| is_digit(c))
        && v.iter().filter(|&&c| is_alphanumeric(c)).count() >= 3
        && (country == "IL" || !crate::text::chars::all_digits(v))
}

/// The leftmost plate of any layout that ends exactly at `end` (within 16 characters before it).
fn plate_ending_at(text: &Text, end: usize) -> Option<(usize, usize)> {
    let mut hit: Option<(usize, usize)> = None;
    for layout in LAYOUTS.iter() {
        for m in layout.rx.find_all(text, end.saturating_sub(16), end) {
            if m.end == end && hit.is_none_or(|(s, _)| m.start < s) {
                hit = Some((m.start, m.end));
            }
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn plates(s: &str) -> Vec<String> {
        run(s).into_iter().filter(|(k, _)| *k == "LICENSE_PLATE").map(|(_, v)| v).collect()
    }

    #[test]
    fn a_plate_after_a_label() {
        assert_eq!(plates("Mein Kennzeichen: M-AB 1234"), ["MAB1234"]);
        // the label and the vehicle word both find it; resolve() keeps one
        assert_eq!(plates("Matrícula del coche: 4821 KLM"), ["4821KLM", "4821KLM"]);
        assert_eq!(plates("immatriculation AB-123-CD"), ["AB123CD"]);
        assert_eq!(plates("Kenteken van de aangemelde auto: KPV-38-T"), ["KPV38T", "KPV38T"]);
    }

    #[test]
    fn a_plate_after_a_vehicle_word() {
        assert_eq!(plates("Fahrzeug: VW Golf, M-XY 482"), ["MXY482"]);
        assert!(plates("my car Golf 1.6 TDI 105 kW").is_empty(), "a model and an engine");
    }

    #[test]
    fn a_postfix_label() {
        assert_eq!(plates("06 AB 4417 plakalı araç"), ["06AB4417"]);
    }

    #[test]
    fn fleets_references_and_codes_stay() {
        assert!(plates("The bus fleet got plates M-AB 1234 and M-AB 1235.").is_empty());
        assert!(plates("car rental booking ref ABC1234").is_empty());
        assert!(plates("part QX-PART-310 car-12 AB").is_empty());
        assert!(plates("registration for the event: AB 123 CD").is_empty());
    }
}
