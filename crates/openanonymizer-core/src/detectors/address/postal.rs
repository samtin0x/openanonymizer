//! Postal anchors: postcodes with their city and street ("1071 KW Amsterdam", "Rue de la Paix, 75002 Paris"),
//! US states with a ZIP code, UK postcodes, Japanese 〒 codes and post-office boxes.
use super::labels::has_street;
use super::lexicon::{ABBR_LOWER_ONLY, PARTICLES, PREFIX_WEAK, SUFFIX, SUFFIX_WEAK, UNIT_WORDS};
use super::signals::count_after;
use super::tokens::{extend_left, extend_right, tokens, TRAIL_NODOT};
use super::words::{is_letter, is_name, is_num_token, is_prefix};
use super::{Need, Span};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{char_has_case, first_is, has_case, is_all_upper, is_lower, is_upper};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{split_ws, trim_chars, trim_end_chars};
use std::sync::LazyLock;

pub(super) static POSTCODE_STRONG: LazyLock<Rx> = rule!("address.postcode_strong");
static POSTCODE_WEAK: LazyLock<Rx> = rule!("address.postcode_weak");
static CITY_AFTER: LazyLock<Rx> = rule!("address.city_after");
static CA_POSTCODE: LazyLock<Rx> = rule!("address.ca_postcode");
static CA_BEFORE: LazyLock<Rx> = rule!("address.ca_before");
pub(super) static CA_GLUED: LazyLock<Rx> = rule!("address.ca_glued");
static CODE_KEY: LazyLock<Rx> = rule!("address.code_key");
static POSTAL_KEY: LazyLock<Rx> = rule!("address.postal_key");
static JP_POSTAL: LazyLock<Rx> = rule!("address.jp_postal");
static TOWN_BEFORE: LazyLock<Rx> = rule!("address.town_before");
static US: LazyLock<Rx> = rule!("address.us");
static UK_POSTCODE: LazyLock<Rx> = rule!("address.uk_postcode");
static PO_BOX: LazyLock<Rx> = rule!("address.po_box");
static YEAR: LazyLock<Rx> = rule!("address.year");

/// A postcode with the street before it (and the city after it), a street-typed name and a postcode, an Indian PIN
/// after the city, or a postcode format strong enough on its own.
pub(super) fn postcode_anchors(t: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    for (rx, is_strong) in [(&POSTCODE_STRONG, true), (&POSTCODE_WEAK, false)] {
        // a strong code read as a year ("2023 AI Act") stays weak until a match resets it
        let mut strong = is_strong;
        for m in rx.find_all(t, 0, t.len()) {
            let text = m.as_str(t);
            if strong && YEAR.is_match_at_start(text) && text.chars().nth(4) == Some(' ') {
                strong = false; // "2023 AI Act": a year, not a Dutch postcode
            }
            if !strong && text.contains('-') && count_after(t, m.end) {
                continue; // a range and a count, not a Polish postcode + town: "Tabelle 3, 10-150 Euro"
            }
            let city = CITY_AFTER.find_anchored(t, m.end, t.len());
            let code = Code {
                start: m.start,
                end: m.end,
                text,
                has_city: city.is_some(),
                span_end: city.map_or(m.end, |c| c.end),
            };
            if let Some(span) = street_and_code(t, &code, strong) {
                spans.push(span);
                continue;
            }
            // a Canadian-shaped code with no city, province or postal label around is a token
            let lone_token = strong
                && CA_POSTCODE.is_full_match(text)
                && !code.has_city
                && CA_BEFORE.find(t, m.start.saturating_sub(30), m.start).is_none();
            if strong && !lone_token && !glued_code(t, m.start, text) {
                spans.push((m.start, code.span_end));
            }
            strong = is_strong;
        }
    }
    if t.as_str().contains('\u{3012}') {
        spans.extend(JP_POSTAL.find_all(t, 0, t.len()).into_iter().map(|m| (m.start, m.end)));
    }
    spans
}

/// A postcode match and the end of the address it closes (after the city, if one follows).
struct Code<'t> {
    start: usize,
    end: usize,
    text: &'t str,
    has_city: bool,
    span_end: usize,
}

/// The address a postcode closes with the street before it: a street line with a number, a street-typed name, or
/// a city before an Indian PIN.
fn street_and_code(t: &Text, code: &Code<'_>, strong: bool) -> Option<(usize, usize)> {
    let left = extend_left(t, code.start, 14);
    let (lo, n, nums) = (left.edge, left.tokens, left.nums);
    let gap = t.sub(lo, code.start);
    let tail = last_word(gap);
    if n > 0 && nums > 0 && (gap.contains(',') || gap.contains('\n')) {
        let first = split_ws(gap).first().map_or("", |w| trim_end_chars(w, ","));
        if is_num_token(tail)
            || UNIT_WORDS.contains(&fold(tail))
            || strong
            || !code.has_city && (gap.matches(',').count() >= 2 || has_street(gap) || code.text.contains(' '))
            || is_num_token(first) && n >= 3
        {
            return Some((lo, code.span_end));
        }
    }
    // a street-typed name with no house number, then a postcode piece: "Rue de la Paix, 75002 Paris",
    // "Brīvības iela, LV-1050 Rīga". The postcode is not a year, and a town stands on one side of it; the
    // span starts on the line of the street word.
    if n > 0 && nums == 0 && gap.contains([',', '\n', '\u{60c}']) && !YEAR.is_full_match(code.text) {
        if let Some(st) = street_word_at(gap) {
            if (code.has_city || town_before(t, code.start)) && !count_after(t, code.end) {
                let line = t.chars()[lo..lo + st].iter().rposition(|&c| c == '\n');
                return Some((line.map_or(lo, |k| lo + k + 1), code.span_end));
            }
        }
    }
    // Indian PIN after the city: "Kamla Colony, Jaipur 302099"
    let indian_pin = !code.has_city
        && code.text.chars().count() == 6
        && n >= 2
        && gap.contains(',')
        && tail.chars().count() >= 4
        && matches!(t.sub(code.end, code.end + 1), "" | "\n" | "," | "." | ")" | "\"" | "'")
        && (first_is(tail, is_upper) && !is_all_upper(tail.chars()) || !has_case(tail));
    indian_pin.then_some((lo, code.span_end))
}

/// The last word of the street part before a postcode, trailing separators and its period removed.
fn last_word(gap: &str) -> &str {
    if trim_chars(gap, " ,\n").is_empty() {
        return "";
    }
    split_ws(trim_end_chars(gap, " ,\n-\u{2013}\u{2014}")).last().map_or("", |w| trim_end_chars(w, "."))
}

/// An unspaced A1B2C3 value under a key such as "`auth_code`=" or "`session_id`": a code, not a postcode.
fn glued_code(t: &Text, start: usize, code: &str) -> bool {
    if !CA_GLUED.is_full_match(code) {
        return false;
    }
    let from = start.saturating_sub(24);
    CODE_KEY.find(t, from, start).is_some() && POSTAL_KEY.find(t, from, start).is_none()
}

/// Offset in `gap` of a street-type word that opens a street name (a prefix type followed by a capitalised or
/// caseless name: "Rue de la Paix", "شارع الأمير", "ul. Długa"), or of a suffix type after a capitalised name
/// ("Brīvības iela", "Kölcsey utca").
fn street_word_at(gap: &str) -> Option<usize> {
    let g = Text::new(gap);
    let toks: Vec<_> = tokens(&g, 0, g.len()).collect();
    for (k, tok) in toks.iter().enumerate() {
        let core = trim_end_chars(tok.s(&g), TRAIL_NODOT);
        let folded = fold(core);
        let low = trim_end_chars(&folded, ".");
        let nxt = toks.get(k + 1).map_or("", |n| n.s(&g));
        if is_prefix(core)
            && !PREFIX_WEAK.contains(low)
            && low.chars().count() >= 2
            && !nxt.is_empty()
            && (first_is(nxt, is_upper) || !first_is(nxt, char_has_case) || PARTICLES.contains(&fold(nxt)))
        {
            return Some(tok.start);
        }
        if k > 0
            && SUFFIX.contains(low)
            && !SUFFIX_WEAK.contains(low)
            && !ABBR_LOWER_ONLY.contains(low)
            && is_name(toks[k - 1].s(&g))
        {
            return Some(toks[k - 1].start);
        }
    }
    None
}

/// A town name right before the postcode at `pos`, after a comma or a line break: "..., Jeddah 21512".
fn town_before(t: &Text, pos: usize) -> bool {
    TOWN_BEFORE.is_match_str(t.sub(pos.saturating_sub(60), pos))
}

/// `, <ST> <ZIP>` for the US, with the street line before it.
pub(super) fn us_states(t: &Text) -> Vec<Span> {
    let mut spans = vec![];
    for m in US.find_all(t, 0, t.len()) {
        let left = extend_left(t, m.start + 1, 14);
        if m.group(1).is_some() && left.tokens >= 1 || left.nums >= 1 && left.tokens >= 3 {
            spans.push(Span { start: left.edge, end: m.end, need: Need::Nothing });
        }
    }
    spans
}

/// A full UK postcode with the street or town before it: "14 Elm Grove, Leeds LS6 2AB", "Baker Street, London NW1
/// 6XE"; not "Laptop Pro M3 16GB".
pub(super) fn uk_postcodes(t: &Text) -> Vec<Span> {
    let mut spans = vec![];
    for m in UK_POSTCODE.find_all(t, 0, t.len()) {
        let left = extend_left(t, m.start, 14);
        let gap = t.sub(left.edge, m.start);
        if left.tokens >= 2 && (left.nums > 0 || gap.contains(',') || gap.contains('\n')) {
            spans.push(Span { start: left.edge, end: m.end, need: Need::Nothing });
        }
    }
    spans
}

/// Post-office boxes as the postal services write them ("PO Box 309", "Apartado de correos 12", "Postbus 1234");
/// a bare "Apartado" / "Apdo." is also the paragraph of a law, so it needs a second signal.
pub(super) fn po_boxes(t: &Text) -> Vec<Span> {
    let mut spans = vec![];
    for m in PO_BOX.find_all(t, 0, t.len()) {
        if count_after(t, m.end) {
            continue;
        }
        let (n_start, _) = m.named("n").expect("the box number is not optional");
        let mut end = extend_right(t, n_start, 30).edge;
        if lower_word_after(t, m.end) {
            end = m.end; // a lowercase word after the box number ends it ("PO Box 309 vs Suite 400")
        }
        let need = Need::from(m.named("s").is_none());
        spans.push(Span { start: m.start, end: end.max(m.end), need });
    }
    spans
}

/// `[ \t]+` and a lowercase letter right after `pos` (within 4 characters).
fn lower_word_after(t: &Text, pos: usize) -> bool {
    let ch = t.chars();
    let end = (pos + 4).min(ch.len());
    let mut i = pos;
    while i < end && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    i > pos && i < end && is_letter(ch[i]) && is_lower(ch[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(s: &str) -> Vec<String> {
        let t = Text::new(s);
        postcode_anchors(&t).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
    }

    #[test]
    fn postcode_with_street_and_city() {
        assert_eq!(codes("Kerkstraat 8, 3511 AB Utrecht"), ["Kerkstraat 8, 3511 AB Utrecht"]);
        assert_eq!(codes("Calle Mayor 12, 28013 Madrid"), ["Calle Mayor 12, 28013 Madrid"]);
        assert_eq!(codes("Rue de la Paix, 75002 Paris"), ["Rue de la Paix, 75002 Paris"]);
        assert_eq!(codes("send to 1071 KW Amsterdam"), ["1071 KW Amsterdam"], "a strong format on its own");
        assert!(codes("the 2023 AI Act").is_empty(), "a year");
        assert!(codes("Tabelle 3, 10-150 Euro").is_empty(), "a range and a count");
    }

    #[test]
    fn canadian_codes_need_context() {
        assert_eq!(codes("Montreal QC H3Z 2Y7"), ["H3Z 2Y7"]);
        assert!(codes("token R5T2W8 ok").is_empty());
        assert!(codes("auth_code=R5T2W8").is_empty());
    }

    #[test]
    fn us_uk_and_po_boxes() {
        let t = Text::new("12 Main St, Springfield, IL 62704");
        let s: Vec<&str> = us_states(&t).iter().map(|sp| t.sub(sp.start, sp.end)).collect();
        assert_eq!(s, ["12 Main St, Springfield, IL 62704"]);
        let t = Text::new("14 Elm Grove, Leeds LS6 2AB");
        let s: Vec<&str> = uk_postcodes(&t).iter().map(|sp| t.sub(sp.start, sp.end)).collect();
        assert_eq!(s, ["14 Elm Grove, Leeds LS6 2AB"]);
        let t = Text::new("PO Box 309 vs Suite 400; Apartado 3 del art\u{ed}culo");
        let s: Vec<(&str, Need)> = po_boxes(&t).iter().map(|sp| (t.sub(sp.start, sp.end), sp.need)).collect();
        assert_eq!(s, [("PO Box 309", Need::Nothing), ("Apartado 3", Need::Signal)]);
    }
}
