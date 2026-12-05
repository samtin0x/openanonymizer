//! Evidence around a street candidate: a count after its number (not a house number), and the second address
//! signal a weak street needs (house-number marker, unit, postcode, city, residence verb).
use super::lexicon::{is_street_word, COUNT_WORDS, UNIT_FLOOR};
use super::words::is_prefix;
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{all_alphabetic, first_is, has_case, is_digit, is_space, is_upper};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{split_ws, trim_chars, trim_end_chars};
use std::sync::LazyLock;

static COUNT_TOK: LazyLock<Rx> = rule!("address.count_tok");
static HU_TIME: LazyLock<Rx> = rule!("address.hu_time");
static HOUSE_MARK: LazyLock<Rx> = rule!("address.house_mark");
static SLASH_NO: LazyLock<Rx> = rule!("address.slash_no");
static ORD_UNIT: LazyLock<Rx> = rule!("address.ord_unit");
static PC_CITY_BEFORE: LazyLock<Rx> = rule!("address.pc_city_before");
static IN_CITY: LazyLock<Rx> = rule!("address.in_city");
pub(super) static PC_NEXT: LazyLock<Rx> = rule!("address.pc_next");
pub(super) static RESIDE_BEFORE: LazyLock<Rx> = rule!("address.reside_before");
static ORDINAL: LazyLock<Rx> = rule!("address.ordinal");
static CITY_COMMA: LazyLock<Rx> = rule!("address.city_comma");

/// The token after `pos` (the end of a number), within 40 characters, is a unit or count word: "30 Minuten",
/// "8 km", "4 ساعات", "45 percig".
pub(super) fn count_after(t: &Text, pos: usize) -> bool {
    let ch = t.chars();
    let end = (pos + 40).min(ch.len());
    let mut i = pos.min(end);
    while i < end && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    let a = i;
    while i < end && !is_space(ch[i]) && !",;:!?()".contains(ch[i]) {
        i += 1;
    }
    if i == a {
        return false;
    }
    let tok = trim_end_chars(t.sub(a, i), ".");
    let low = fold(tok);
    COUNT_WORDS.contains(&low) || COUNT_TOK.is_full_match(tok) || HU_TIME.is_full_match(&low)
}

/// The folded text before `a` (50 characters) ends with a residence verb and its preposition ("wir wohnen im",
/// "jeg bor på").
pub(super) fn reside_before(t: &Text, a: usize) -> bool {
    RESIDE_BEFORE.is_match_str(&fold(t.sub(a.saturating_sub(50), a)))
}

/// Evidence beyond "street-type word + number" in `t[a..b]` or right around it: a house-number marker ("No. 5",
/// "#13-45", "д. 27"), a slash house number ("62/3"), a flat / floor / staircase unit ("4º A", "1. sal", "Apt 4",
/// "D 21"), postcode + city before the street, ", City" after it, a residence verb before it (when `reside`), or
/// a comma and a further named street piece ("شقة 3، عمارة 8، شارع الأهرام").
pub(super) fn second_signal(t: &Text, a: usize, b: usize, reside: bool) -> bool {
    let seg = t.sub(a, b);
    let st = Text::new(seg);
    if HOUSE_MARK.find(&st, 0, st.len()).is_some()
        || SLASH_NO.find(&st, 0, st.len()).is_some()
        || ORD_UNIT.find(&st, 0, st.len()).is_some()
    {
        return true;
    }
    if PC_CITY_BEFORE.find(t, a.saturating_sub(40), b).is_some()
        || IN_CITY.find(t, a, (b + 40).min(t.len())).is_some()
        || PC_NEXT.find_anchored(t, b, t.len()).is_some()
        || reside && reside_before(t, a)
    {
        return true;
    }
    unit_tokens(seg) || comma_pieces(t, a, b)
}

/// A unit word and its value, an ordinal floor, or a Finnish staircase among the tokens of `seg`.
fn unit_tokens(seg: &str) -> bool {
    let spaced = seg.replace(',', " , ").replace('\u{60c}', " \u{60c} ");
    let toks = split_ws(&spaced);
    for k in 0..toks.len().saturating_sub(1) {
        let (tk, nxt) = (toks[k], toks[k + 1]);
        let fn_ = fold(trim_chars(nxt, ".,:"));
        if k > 0
            && UNIT_FLOOR.contains(&fold(trim_chars(tk, ".:,")))
            && (first_is(nxt, is_digit) || trim_chars(nxt, ".,").chars().count() == 1 || UNIT_FLOOR.contains(&fn_))
        {
            return true;
        }
        if k > 0 && ORDINAL.is_full_match(tk) && UNIT_FLOOR.contains(&fn_) {
            return true; // "19, 1. sal", "58, 4. tv."
        }
        if first_is(tk, is_digit)
            && trim_end_chars(nxt, ".,").chars().count() == 1
            && first_is(nxt, is_upper)
            && k + 2 < toks.len()
            && first_is(toks[k + 2], is_digit)
        {
            return true; // Finnish staircase "6 D 21"
        }
    }
    false
}

/// After a comma in or right after `t[a..b]`: ", City" (not a street, unit or count word), or another named street
/// piece (a street type and a name).
fn comma_pieces(t: &Text, a: usize, b: usize) -> bool {
    for (pos, &c) in t.chars().iter().enumerate().take(b + 2).skip(a) {
        if c != ',' && c != '\u{60c}' {
            continue;
        }
        if let Some(c) = CITY_COMMA.find_anchored(t, pos, t.len()) {
            let words = trim_chars(c.as_str(t), " \t,\u{60c}");
            let plain = words.split([' ', '\t', '-']).filter(|w| !w.is_empty()).all(|w| {
                let f = fold(w);
                !(is_street_word(&f) || COUNT_WORDS.contains(&f) || UNIT_FLOOR.contains(&f))
            });
            if plain {
                return true;
            }
        }
        if let Some((first, name)) = comma_piece(t, pos) {
            let name = trim_end_chars(name, ".,\u{60c}");
            if is_prefix(trim_end_chars(first, ",\u{60c}"))
                && trim_end_chars(first, ".,\u{60c}").chars().count() >= 2
                && name.chars().count() >= 2
                && all_alphabetic(name.chars())
                && (first_is(name, is_upper) || !has_case(name))
            {
                return true;
            }
        }
    }
    false
}

/// The two words after the comma at `pos`, within 60 characters: `[,،][ \t]*(\S+)[ \t]+(\S+)`.
fn comma_piece(t: &Text, pos: usize) -> Option<(&str, &str)> {
    let ch = t.chars();
    let end = (pos + 60).min(ch.len());
    let mut i = pos + 1;
    while i < end && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    let a1 = i;
    while i < end && !is_space(ch[i]) {
        i += 1;
    }
    let b1 = i;
    while i < end && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    let a2 = i;
    while i < end && !is_space(ch[i]) {
        i += 1;
    }
    (b1 > a1 && a2 > b1 && i > a2).then(|| (t.sub(a1, b1), t.sub(a2, i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(s: &str) -> bool {
        let t = Text::new(s);
        second_signal(&t, 0, t.len(), true)
    }

    #[test]
    fn counts_after_a_number() {
        for s in ["30 Minuten", " 8 km", "x 64 GB", "4 \u{633}\u{627}\u{639}\u{627}\u{62a}", "45 percig", "3%"] {
            let t = Text::new(s);
            let pos = s.char_indices().find(|(_, c)| c.is_ascii_digit()).map(|(i, _)| i).unwrap();
            let end = s[pos..].find(|c: char| !c.is_ascii_digit()).map_or(s.len(), |e| pos + e);
            assert!(count_after(&t, t.char_index(end)), "{s}");
        }
        assert!(!count_after(&Text::new("12 Madrid"), 2));
        assert!(!count_after(&Text::new("12"), 2));
    }

    #[test]
    fn second_signals() {
        assert!(signal("Plaza Mayor No. 5"), "a house-number marker");
        assert!(signal("Calle 26 # 13-45"));
        assert!(signal("Feldweg 62/3"), "a slash number");
        assert!(signal("Calle Olmo 4\u{ba}"), "an ordinal floor");
        assert!(signal("Nordre gate 7, Oslo"), "a city after a comma");
        assert!(signal("Sitzplatz 23, 1. sal"), "an ordinal floor unit");
        assert!(signal("Kultur Platz 4 Apt 3"), "a unit and its number");
        assert!(!signal("Sitzplatz 23"));
        assert!(!signal("Fashion Platz 4, 30 km"), "a count is not a city");
    }

    #[test]
    fn a_residence_verb_counts_before_the_street() {
        let t = Text::new("wir wohnen jetzt im Mittelweg 20");
        assert!(second_signal(&t, 20, t.len(), true));
        assert!(!second_signal(&t, 20, t.len(), false));
    }
}
