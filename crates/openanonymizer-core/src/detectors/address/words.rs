//! Tests on one word of an address: its kind, street types written before the name or glued to it, house numbers.
use super::lexicon::{self, ABBREV, HE_PREFIX, HOUSE_MARKERS, PARTICLES, PREFIX, STOP, SUFFIX, UNIT_WORDS};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{first_is, has_case, is_all_lower, is_all_upper, is_digit, is_upper};
use crate::text::fold::fold;
use crate::util::trim_end_chars;
use std::sync::LazyLock;

static NUMTOK: LazyLock<Rx> = rule!("address.numtok");
static WORDTOK: LazyLock<Rx> = rule!("address.wordtok");
static GLUED: LazyLock<Rx> = rule!("address.glued");
static GLUED_ABBR: LazyLock<Rx> = rule!("address.glued_abbr");
static LATIN_STR: LazyLock<Rx> = rule!("address.latin_str");
static HOUSENO: LazyLock<Rx> = rule!("address.houseno");
static YEAR: LazyLock<Rx> = rule!("address.year");

/// "דרך" (way), which after a Hebrew one-letter prefix means "via" or "usually", not a street.
const HE_DERECH: &str = "\u{5d3}\u{5e8}\u{5da}";
const DASHES: [&str; 4] = ["-", "\u{2013}", "\u{2014}", "/"];

/// What a token of a street run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A dash or slash between two pieces.
    Dash,
    /// A house number, postcode or number marker ("12", "5A", "#3", "No: 47").
    Num,
    /// A lower-case particle of a name ("de", "van", "di").
    Particle,
    /// A house-number marker ("nr", "br", "číslo").
    Marker,
    /// A street, unit or flat word ("calle", "piso", "str").
    Unit,
    /// A word with a capital letter.
    Word,
    /// A word of a script without case (Arabic, Hebrew, Devanagari, ...).
    Caseless,
    /// Any other lower-case word.
    Lower,
}

/// A house number, number marker or numbered token ("12", "5A/1", "#13-45", "№3824", "No.5").
pub(super) fn is_num_token(core: &str) -> bool {
    NUMTOK.is_full_match(core)
}

/// A token that is one word (letters, apostrophes, inner hyphens, slashes and periods, combining marks).
pub(super) fn is_word_token(core: &str) -> bool {
    WORDTOK.is_full_match(core)
}

/// The kind of a token (its trailing punctuation removed), or None when it cannot be part of an address.
pub(super) fn classify(core: &str) -> Option<Kind> {
    if DASHES.contains(&core) {
        return Some(Kind::Dash);
    }
    if is_num_token(core) {
        return Some(Kind::Num);
    }
    if !is_word_token(core) {
        return None;
    }
    let low = fold(core);
    if STOP.contains(&low) {
        return None;
    }
    if PARTICLES.contains(&low) && is_all_lower(core.chars()) {
        return Some(Kind::Particle);
    }
    if HOUSE_MARKERS.contains(&low) && !UNIT_WORDS.contains(&low) {
        return Some(Kind::Marker);
    }
    if UNIT_WORDS.contains(&low) || SUFFIX.contains(&low) || lexicon::prefix_lower_ok(trim_end_chars(&low, ".")) {
        return Some(Kind::Unit);
    }
    if core.chars().any(is_upper) {
        return Some(Kind::Word);
    }
    if !has_case(core) {
        return Some(Kind::Caseless);
    }
    Some(Kind::Lower)
}

/// `[^\W\d_]` of the rules: a letter, or a number character that is not a decimal digit.
pub(super) fn is_letter(c: char) -> bool {
    crate::text::chars::is_alphanumeric(c) && !crate::matching::is_regex_digit(c)
}

/// One capital letter, or a word with a period inside ("J.", "St.Pauli").
pub(super) fn initials(core: &str) -> bool {
    let mut it = core.chars();
    matches!((it.next(), it.next()), (Some(c), None) if is_upper(c)) || core.contains('.')
}

/// A word that is written abbreviated with a period: a street, unit or house-number abbreviation, an initial, or
/// a street type abbreviated and glued to the name ("Hauptstr", "Storgt").
pub(super) fn abbrev(core: &str) -> bool {
    ABBREV.contains(&fold(core)) || initials(core) || matches!(glued_abbr(core), Some("str" | "gt"))
}

/// A street type written before the name ("Calle", "rue", "ul.", "C/", "ברחוב"), or a capitalised long type with
/// two letters swapped ("Aveniad").
pub(super) fn is_prefix(tok: &str) -> bool {
    if tok == "C/" {
        return true;
    }
    if tok.is_empty() {
        return false;
    }
    let dot = tok.ends_with('.');
    let mut low = fold(trim_end_chars(tok, "."));
    let mut rest = low.chars();
    if rest.next().is_some_and(|c| HE_PREFIX.has(c)) {
        let tail = rest.as_str();
        if !lexicon::is_street_type(&low) && lexicon::is_street_type(tail) && tail != HE_DERECH {
            low = tail.to_owned();
        }
    }
    if lexicon::is_street_type(&low) {
        if PREFIX.dot_only.contains(&low) && !dot && low.chars().count() <= 3 {
            return false;
        }
        if !has_case(tok) {
            return true;
        }
        return first_is(tok, is_upper) || lexicon::prefix_lower_ok(&low) || dot && PREFIX.dot_only.contains(&low);
    }
    first_is(tok, is_upper) && lexicon::is_type_anagram(&low)
}

/// The street type glued to the end of a capitalised name ("Ahornstraße" -> "strasse", "Lönnbergsgatan" ->
/// "gatan"), or None.
pub(super) fn glued_type(core: &str) -> Option<String> {
    let n = core.chars().count();
    if !first_is(core, is_upper) || core.chars().take(n.saturating_sub(1)).any(|c| c == '.') {
        return None;
    }
    let folded = crate::text::Text::from(fold(core));
    let found = GLUED.find_exact(&folded, 0, folded.len())?;
    let (a, b) = found.group(1)?;
    let ty = folded.sub(a, b);
    if ty == "gade" && a < 4 {
        return None; // a word ending in -gade after a 1-3 letter stem, not a Danish "<Name>gade" ("Lindegade")
    }
    Some(ty.to_owned())
}

/// Whether `core` ends in a glued street type.
pub(super) fn glued(core: &str) -> bool {
    glued_type(core).is_some()
}

/// The abbreviated street type glued to a capitalised name, written with a period ("Hauptstr" -> "str",
/// "Storgt" -> "gt", "Kungsg" -> "g"; given here without the period), or None.
pub(super) fn glued_abbr(core: &str) -> Option<&'static str> {
    if !first_is(core, is_upper) || core.contains('.') {
        return None;
    }
    let folded = crate::text::Text::from(fold(core));
    let found = GLUED_ABBR.find_exact(&folded, 0, folded.len())?;
    let (a, b) = found.group(1)?;
    let (c, d) = found.group(2)?;
    let stem = folded.sub(a, b);
    let ty = match folded.sub(c, d) {
        "str" => "str",
        "gt" => "gt",
        _ => "g",
    };
    if ty == "str" && LATIN_STR.is_match_str(stem) {
        return None; // "Illustr. 5", "Substr. 12", "Instr. 3": a Latin loanword cut inside its "-str-" root
    }
    if ty == "gt" && stem.ends_with('i') {
        // German -igen verbs form their participle in -igt ("Erledigt. 3 Aufgaben"); no Norwegian "<Name>gt."
        // street stem ends in "i"
        return None;
    }
    Some(ty)
}

/// A four-digit year from 1900 to 2099, the whole token.
pub(super) fn is_year(s: &str) -> bool {
    YEAR.is_full_match(s)
}

/// The shape of a house number, the whole token ("12", "5A", "5A/1", "12-14", "7,").
pub(super) fn is_houseno_shape(s: &str) -> bool {
    HOUSENO.is_full_match(s)
}

/// A house number that is not a year, closing brackets and quotes aside.
pub(super) fn house_no(tok: &str) -> bool {
    is_houseno_shape(trim_end_chars(tok, ")]\u{bb}\"'\u{201d};:")) && !is_year(trim_end_chars(tok, ".,"))
}

/// A house-number marker word that may stand before the number ("nr", "č.", "No", "n°", "№").
pub(super) fn is_house_marker(low: &str) -> bool {
    HOUSE_MARKERS.contains(low) || matches!(low, "no" | "n\u{b0}" | "n\u{ba}" | "\u{2116}")
}

/// A capitalised name word (not all capitals, no digits), a trailing comma aside: "Olavs", not "T3" or "CPH".
pub(super) fn is_name(tok: &str) -> bool {
    let w = trim_end_chars(tok, ",");
    first_is(w, is_upper) && !is_all_upper(w.chars()) && is_word_token(w) && !w.chars().any(is_digit)
}

/// A particle word in lower case ("de", "van", "di").
pub(super) fn is_lower_particle(t: &str) -> bool {
    PARTICLES.contains(&fold(t)) && is_all_lower(t.chars())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_tells_numbers_words_and_units_apart() {
        assert_eq!(classify("12"), Some(Kind::Num));
        assert_eq!(classify("5A/1"), Some(Kind::Num));
        assert_eq!(classify("#3"), Some(Kind::Num));
        assert_eq!(classify("-"), Some(Kind::Dash));
        assert_eq!(classify("de"), Some(Kind::Particle));
        assert_eq!(classify("De"), Some(Kind::Word), "a capitalised particle is a name word");
        assert_eq!(classify("nr"), Some(Kind::Marker));
        assert_eq!(classify("piso"), Some(Kind::Unit));
        assert_eq!(classify("calle"), Some(Kind::Unit), "a prefix type valid in lower case");
        assert_eq!(classify("Mayor"), Some(Kind::Word));
        assert_eq!(classify("\u{5d4}\u{5d2}\u{5e4}\u{5df}"), Some(Kind::Caseless));
        assert_eq!(classify("house"), Some(Kind::Unit));
        assert_eq!(classify("garden"), Some(Kind::Lower));
        assert_eq!(classify("Thanks"), None, "a stop word ends a run");
        assert_eq!(classify("a@b"), None);
    }

    #[test]
    fn prefix_types_and_their_case_rules() {
        assert!(is_prefix("Calle"));
        assert!(is_prefix("calle"), "valid in lower case");
        assert!(!is_prefix("place"), "only capitalised");
        assert!(is_prefix("Av."));
        assert!(!is_prefix("Av"), "an abbreviation needs its period");
        assert!(is_prefix("C/"));
        assert!(is_prefix("Aveniad"), "two letters swapped");
        assert!(is_prefix("\u{5d1}\u{5e8}\u{5d7}\u{5d5}\u{5d1}"), "Hebrew 'in street'");
        assert!(!is_prefix(""));
    }

    #[test]
    fn glued_types_need_a_stem() {
        assert_eq!(glued_type("Ahornstra\u{df}e").as_deref(), Some("strase"), "ß folds to s");
        assert_eq!(glued_type("Ahornstrasse").as_deref(), Some("strasse"));
        assert_eq!(glued_type("Kerkstraat").as_deref(), Some("straat"));
        assert_eq!(glued_type("Brigade"), None, "too short a stem before -gade");
        assert_eq!(glued_type("Lindegade").as_deref(), Some("gade"));
        assert_eq!(glued_type("kerkstraat"), None, "lower case");
        assert_eq!(glued_abbr("Hauptstr"), Some("str"));
        assert_eq!(glued_abbr("Storgt"), Some("gt"));
        assert_eq!(glued_abbr("Illustr"), None, "a Latin root");
        assert_eq!(glued_abbr("Erledigt"), None, "a participle");
    }

    #[test]
    fn house_numbers_are_not_years() {
        assert!(house_no("12"));
        assert!(house_no("5A,"));
        assert!(house_no("7)"));
        assert!(!house_no("1999"));
        assert!(!house_no("40271938"), "too long");
        assert!(is_name("Olavs"));
        assert!(!is_name("CPH"));
        assert!(!is_name("T3"));
    }
}
