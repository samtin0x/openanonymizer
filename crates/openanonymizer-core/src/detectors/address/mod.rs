//! Postal addresses, by anchor and extension, by field label, and as records in JSON and markdown tables.
//!
//! Anchors are public conventions, not a gazetteer, and every language is tried on every text:
//!
//! - a street type written before the name (Calle, rue, via, Rua, ул., רחוב, شارع, Flat ...), extended right;
//! - a street type glued to the name or written after it (Ahornstraße 9, Lönnbergsgatan 17, Kölcsey utca 63,
//!   Papatya Cad.) followed by a house number, extended right;
//! - `<ST> <ZIP>` for the US, a full UK postcode, and postcode + city formats (1071 KW Amsterdam, 1249-068
//!   Lisboa, H3Z 2Y7, 〒604-8137, 113 49 Stockholm, CEP 01318-902), extended left and right;
//! - `<number> <Words> <USPS street suffix>`, extended right;
//! - a field label (Adresse:, Anschrift:, osoite:, 住所：, 주소:, ที่อยู่:, כתובת:, "`home_address`": ...), whose value
//!   is taken when it looks like an address;
//! - the shapes of Chinese, Japanese, Korean and Thai addresses (no word spaces).
//!
//! A run only counts when it also carries a number (house number or postcode), so "Calle Mayor" or "Baker Street"
//! on their own stay untouched; a labelled value may instead carry a street-type word. A street-type word and a
//! number alone ("Sitzplatz 23", "Plaza 4 de la liga") need a second address signal.
mod labels;
mod lexicon;
mod postal;
mod scripts;
mod signals;
mod streets;
mod structured;
mod tokens;
mod value;
mod words;

use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{is_digit, is_space};
use crate::text::fold::fold;
use crate::text::Text;
use std::sync::LazyLock;

static GAP: LazyLock<Rx> = rule!("address.gap");
static POSTCODE_ALONE: LazyLock<Rx> = rule!("address.postcode_alone");
static CITY_LINE: LazyLock<Rx> = rule!("address.city_line");
static LIST_TAIL: LazyLock<Rx> = rule!("address.list_tail");

/// How much a street run needs a second address signal (merged runs keep the weakest need).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    /// None: the anchor is evidence enough.
    Nothing,
    /// Any second signal.
    Signal,
    /// A second signal other than a residence verb.
    SignalBesidesResidence,
}

impl From<bool> for Need {
    fn from(weak: bool) -> Need {
        if weak {
            Need::Signal
        } else {
            Need::Nothing
        }
    }
}

/// A candidate address span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    start: usize,
    end: usize,
    need: Need,
}

impl Span {
    fn strong(start: usize, end: usize) -> Span {
        Span { start, end, need: Need::Nothing }
    }
}

/// No-break spaces (French typography "Adresse\u{202f}:", text copied from PDFs: "Straße\u{a0}11") read as spaces;
/// one character for one, so offsets stay the same. None when `t` has none.
fn without_nbsp(t: &Text) -> Option<Text> {
    let nbsp = |c: char| matches!(c, '\u{a0}' | '\u{202f}' | '\u{2007}');
    let s = t.as_str();
    if s.is_ascii() || !s.contains(nbsp) {
        return None;
    }
    Some(Text::from(s.chars().map(|c| if nbsp(c) { ' ' } else { c }).collect::<String>()))
}

/// The value of an address match: whitespace runs as one space, lower case.
fn address_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out.to_lowercase()
}

/// The postal addresses of `text`: free-text addresses, then the address fields of JSON and table records.
#[must_use]
pub fn find(text: &Text) -> Vec<Match> {
    find_folded(text, &Text::from(fold(text.as_str())))
}

/// [`find`] with the folded text (`fold(text)`) already at hand.
#[must_use]
pub fn find_folded(text: &Text, folded: &Text) -> Vec<Match> {
    let (owned_t, owned_f);
    let (t, f) = match without_nbsp(text) {
        Some(clean) => {
            owned_f = Text::from(fold(clean.as_str()));
            owned_t = clean;
            (&owned_t, &owned_f)
        }
        None => (text, folded),
    };
    let mut out = addresses(t, f);
    out.extend(structured::structured_addresses(t));
    out
}

/// The free-text addresses of `t` (anchors, labels, script shapes); `f` is its folded form.
fn addresses(t: &Text, f: &Text) -> Vec<Match> {
    let matched = |a: usize, b: usize| Match::new(a, b, "ADDRESS", address_value(t.sub(a, b)), Reason::Address);
    if !t.chars().iter().any(|&c| is_digit(c)) && !scripts::has_cjk_number(t) {
        if !t.as_str().contains([':', '\u{ff1a}']) {
            return vec![];
        }
        // a street-name field holds a name without a number ("Ulice: Lipová")
        return labels::street_labels(t, f).into_iter().map(|(a, b)| matched(a, b)).collect();
    }
    let mut spans = streets::street_anchors(t, f);
    spans.extend(postal::us_states(t));
    spans.extend(postal::uk_postcodes(t));
    spans.extend(streets::usps_streets(t));
    spans.extend(postal::po_boxes(t));
    spans.extend(postal::postcode_anchors(t).into_iter().map(|(a, b)| Span::strong(a, b)));
    spans.extend(scripts::script_addresses(t).into_iter().map(|(a, b)| Span::strong(a, b)));
    spans.extend(labels::labelled(t, f).into_iter().map(|(a, b)| Span::strong(a, b)));
    spans.sort_unstable();
    merge(t, spans).into_iter().filter_map(|s| keep(t, s)).map(|(a, b)| matched(a, b)).collect()
}

/// Overlapping spans, and spans with only ", " (or a city line before a postcode) between them, are one address.
fn merge(t: &Text, spans: Vec<Span>) -> Vec<Span> {
    let mut merged: Vec<Span> = vec![];
    for s in spans {
        if let Some(last) = merged.last_mut() {
            let joined = s.start <= last.end
                || GAP.find_exact(t, last.end, s.start).is_some()
                || POSTCODE_ALONE.find_exact(t, s.start, s.end).is_some()
                    && CITY_LINE.find_exact(t, last.end, s.start).is_some();
            if joined {
                last.end = last.end.max(s.end);
                last.need = last.need.min(s.need);
                continue;
            }
        }
        merged.push(s);
    }
    merged
}

/// The final extent of a merged span, or None when it is dropped: a weak run without a second signal, or a run
/// whose only number is a list marker on the next line ("Fjordveien 9\n4. Avslutning").
fn keep(t: &Text, s: Span) -> Option<(usize, usize)> {
    let (a, mut b) = (s.start, s.end);
    if s.need != Need::Nothing && !signals::second_signal(t, a, b, s.need < Need::SignalBesidesResidence) {
        return None;
    }
    if let Some(lm) = LIST_TAIL.find(t, a, b) {
        if b < t.len() && matches!(t.ch(b), '.' | ')') {
            b = lm.start;
            if !t.slice(a, b).iter().any(|&c| is_digit(c)) {
                return None;
            }
        }
    }
    (b > a).then_some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str) -> Vec<String> {
        let t = Text::new(s);
        find(&t).into_iter().map(|m| t.sub(m.start, m.end).to_owned()).collect()
    }

    #[test]
    fn anchors_merge_into_one_address() {
        assert_eq!(
            found("Env\u{ed}elo a Calle Mayor 12, 3\u{ba} B, 28013 Madrid."),
            ["Calle Mayor 12, 3\u{ba} B, 28013 Madrid"]
        );
        assert_eq!(
            found("Kerkstraat 8 | 3511 AB Utrecht"),
            ["Kerkstraat 8", "3511 AB Utrecht"],
            "a bar is a field separator"
        );
        assert_eq!(
            found("880, rue Laval, bureau 410\nSherbrooke (Qu\u{e9}bec) J1H 4K2"),
            ["880, rue Laval, bureau 410\nSherbrooke (Qu\u{e9}bec) J1H 4K2"]
        );
    }

    #[test]
    fn a_street_name_alone_is_not_an_address() {
        assert!(found("We met on Baker Street yesterday afternoon").is_empty());
        assert!(found("Calle Mayor es bonita").is_empty());
    }

    #[test]
    fn weak_runs_need_a_second_signal() {
        assert!(found("Sitzplatz 23 ist frei").is_empty());
        assert_eq!(found("Sitzplatz 23, 1. sal"), ["Sitzplatz 23, 1. sal"]);
        assert!(found("Plaza 4 de la liga").is_empty());
        assert!(found("Hotel gate 9").is_empty());
    }

    #[test]
    fn a_list_marker_is_not_a_house_number() {
        assert_eq!(found("Fjordveien 9\n4. Avslutning"), ["Fjordveien 9"]);
    }

    #[test]
    fn a_street_field_without_digits() {
        assert_eq!(found("Ulice: Lipov\u{e1} t\u{159}\u{ed}da\nM\u{11b}sto: Brno"), ["Lipov\u{e1} t\u{159}\u{ed}da"]);
        assert!(found("Street: Flooded").is_empty());
        assert!(found("no digits and no labels here").is_empty());
    }

    #[test]
    fn no_break_spaces_read_as_spaces() {
        let t = Text::new("Adresse\u{202f}: Stra\u{df}e\u{a0}11, Berlin");
        let ms = find(&t);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].value, "stra\u{df}e 11, berlin");
    }

    #[test]
    fn values_are_lower_case_with_single_spaces() {
        assert_eq!(address_value("Calle  Mayor\n12"), "calle mayor 12");
    }
}
