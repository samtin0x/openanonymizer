//! Street anchors: a street type before the name ("Calle", "rue", "ul.", "רחוב"), after it ("Kölcsey utca 63",
//! "Olavs gate 6"), glued to it ("Ahornstraße 9", "Hauptstr. 5", "Ringstr.12"), each with a house number, and the
//! street run that extends from the anchor.
use super::lexicon::{
    self, ABBR_LOWER_ONLY, ABBR_WEAK, ARTICLES, COUNT_WORDS, GENITIVE_TYPES, GLUED_WEAK, LOWER_NAMED, PARTICLES,
    PREFIX, PREFIX_WEAK, R2_LOWER_ONLY, SLAVIC_LOCATIVE, SUFFIX, SUFFIX_LOWER, SUFFIX_WEAK, TR_SUFFIX, USPS, USPS_WEAK,
};
use super::signals::{count_after, reside_before, PC_NEXT};
use super::tokens::{all_tokens, extend_right, sep_ok, Tok, CLOSE_Q, OPEN_Q, TRAIL, TRAIL_NODOT};
use super::words::{
    glued_abbr, glued_type, house_no, is_house_marker, is_houseno_shape, is_letter, is_lower_particle, is_name,
    is_prefix, is_year,
};
use super::{Need, Span};
use crate::matching::{is_regex_digit, Rx};
use crate::rule;
use crate::text::chars::{
    all_alphabetic, char_has_case, first_is, has_case, is_all_lower, is_alphabetic, is_alphanumeric, is_digit,
    is_lower, is_upper,
};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{trim_end_chars, trim_start_chars, trim_ws};
use aho_corasick::{AhoCorasick, AhoCorasickKind};
use std::sync::LazyLock;

pub(super) static NUM_FIRST: LazyLock<Rx> = rule!("address.num_first");
static LOC_PREP: LazyLock<Rx> = rule!("address.loc_prep");
static NORDIC_IN: LazyLock<Rx> = rule!("address.nordic_in");
static AIRPORT: LazyLock<Rx> = rule!("address.airport");
static GLUED_ABBR_NO: LazyLock<Rx> = rule!("address.glued_abbr_no");

/// The street runs of `t`; `f` is its folded form (same length, so a token's folded form is a slice of it).
pub(super) fn street_anchors(t: &Text, f: &Text) -> Vec<Span> {
    let toks = all_tokens(t);
    let mut spans = vec![];
    for i in 0..toks.len() {
        if let Some(span) = street_at(t, f, &toks, i) {
            spans.push(span);
        }
    }
    spans
}

/// The anchor found at token `i`: where its run starts, the minimum token count, how much it needs a second
/// signal, and whether the token itself carries the house number ("Ringstr.12").
struct Anchor {
    start: usize,
    min_tokens: usize,
    need: Need,
    glued_number: bool,
}

/// The street run anchored at token `i`, if any.
fn street_at(text: &Text, folded: &Text, toks: &[Tok], i: usize) -> Option<Span> {
    let found = toks[i];
    let raw = found.s(text);
    let core = if raw.ends_with('\'') && !first_is(raw, |c| c.is_ascii()) {
        trim_end_chars(raw, ";:!?)\u{bb}\"\u{201d}") // Hebrew "שד'" (geresh typed as an apostrophe)
    } else {
        trim_end_chars(raw, TRAIL_NODOT)
    };
    if core.is_empty() || !first_is(core, is_alphabetic) && core != "C/" {
        return None;
    }
    let low = folded.sub(found.start, found.start + trim_end_chars(core, ".").chars().count());
    let nxt_num = toks.get(i + 1).is_some_and(|n| first_is(n.s(text), is_digit));
    if !candidate(core, low, nxt_num) {
        return None;
    }
    if core.starts_with("C/") && !calle(text, toks, i) {
        return None;
    }
    if low == "al" && i > 0 && fold(toks[i - 1].s(text)) == "et" {
        return None; // "Kowalski et al. Nature 2019": a citation, not Polish "al." (aleja)
    }
    let anchor = match prefix_anchor(text, toks, i, core, low) {
        Prefix::Skip => return None,
        Prefix::Anchor(a) => a,
        Prefix::Nothing => other_anchor(text, toks, i, core, low, nxt_num)?,
    };
    let run = extend_right(text, anchor.start, 30);
    let (mut start, mut n, mut nums) = (anchor.start, run.tokens, run.nums + usize::from(anchor.glued_number));
    let end = run.edge;
    if let Some(hn_end) = first_number_end(text, found.end, end) {
        if count_after(text, hn_end) {
            return None; // "Feldweg 30 Minuten", "Camino 8 km", "Pumppu 3 on huollossa 6 viikkoa"
        }
    }
    let mut need = anchor.need;
    if only_years(text, found.end, end) {
        need = need.max(Need::Signal); // the only number is a year ("Calle Mayor 1999 fue un año duro")
    }
    if let Some(lm) = NUM_FIRST.find(text, start.saturating_sub(12), start) {
        (start, nums, n) = (lm.start, nums + 1, n + 1); // number first: "9 rue ...", "806, boulevard ..."
    }
    (nums >= 1 && n >= anchor.min_tokens).then_some(Span { start, end, need })
}

/// The cheap filter: a street type, a house number next, "C/", a Hebrew prefix letter, a typo candidate, or a
/// glued "Ringstr.12".
fn candidate(core: &str, low: &str, nxt_num: bool) -> bool {
    lexicon::is_street_word(low)
        || nxt_num
        || core.starts_with("C/")
        || low.chars().next().is_some_and(|c| lexicon::HE_PREFIX.has(c))
        || first_is(core, is_upper) && lexicon::is_type_anagram(low)
        || dotted_number(core)
}

/// A period inside the token and a digit at its end, trailing periods aside ("Ringstr.12").
fn dotted_number(core: &str) -> bool {
    let n = core.chars().count();
    core.chars().take(n.saturating_sub(1)).any(|c| c == '.')
        && trim_end_chars(core, ".").chars().last().is_some_and(is_digit)
}

/// What the prefix-type test found at a token.
enum Prefix {
    /// The token is a common noun, not a street type: no anchor at all.
    Skip,
    /// A prefix-type anchor.
    Anchor(Anchor),
    /// No prefix type here; the suffix and glued forms may still apply.
    Nothing,
}

/// The prefix-type anchors: a type before the name, or "bd" after a house number.
fn prefix_anchor(t: &Text, toks: &[Tok], i: usize, core: &str, low: &str) -> Prefix {
    // a type that is written both before and after the name ("Ulica grada Vukovara 23" / "Prešernova ulica 14a"):
    // after a capitalised name and before a house number it is the suffix form
    let suffix_first = SUFFIX.contains(low)
        && lexicon::is_street_type(low)
        && i > 0
        && is_name(toks[i - 1].s(t))
        && !ARTICLES.contains(&fold(toks[i - 1].s(t)))
        && house_no_at(t, toks, i + 1);
    if suffix_first {
        return Prefix::Nothing;
    }
    let m = toks[i];
    let num_first = || NUM_FIRST.find(t, m.start.saturating_sub(12), m.start).is_some();
    if is_prefix(core)
        || core.starts_with("C/")
        || lexicon::is_street_type(low) && low.chars().count() >= 4 && num_first()
        || LOWER_NAMED.contains(low) && named_number(t, toks, i)
    {
        if PREFIX.cap_name.contains(low) && first_is(core, is_lower) && !cap_name_next(t, toks, i) {
            return Prefix::Skip; // "osiedle liczy 15", "η οδός είναι 2 χιλιόμετρα": a common noun
        }
        // lowercase types count after a house number: "27 route des Pins"
        let weak = bare_prefix(t, toks, i) || PREFIX_WEAK.contains(low);
        return Prefix::Anchor(Anchor { start: m.start, min_tokens: 3, need: Need::from(weak), glued_number: false });
    }
    if low == "bd" && matches!(core, "bd" | "Bd") && num_first() && cap_after_particles(t, toks, i) {
        // La Poste writes "bd" without a period after the house number ("12 bd Voltaire"); lowercase "bd" is also a
        // comic book ("3 bd de Lucky Luke"), so it needs a second signal too
        return Prefix::Anchor(Anchor { start: m.start, min_tokens: 3, need: Need::Signal, glued_number: false });
    }
    Prefix::Nothing
}

/// The suffix-type and glued anchors, tried when no prefix anchor took the token.
fn other_anchor(t: &Text, toks: &[Tok], i: usize, core: &str, low: &str, nxt_num: bool) -> Option<Anchor> {
    if suffix_form(t, toks, i, core, low) {
        return suffix_anchor(t, toks, i, low);
    }
    let m = toks[i];
    if nxt_num {
        let next = toks[i + 1];
        let nxt = next.s(t);
        if is_houseno_shape(nxt) {
            if let Some(gt) = glued_type(trim_end_chars(core, ".,")) {
                if !trim_ws(t.sub(m.end, next.start)).is_empty() || is_year(trim_end_chars(nxt, ".,")) {
                    return None;
                }
                let need = Need::from(GLUED_WEAK.contains(&gt));
                return Some(Anchor { start: m.start, min_tokens: 2, need, glued_number: false });
            }
        }
        if let Some(ga) = core.strip_suffix('.').and_then(glued_abbr) {
            if house_no(nxt) && t.sub(m.end, next.start) == " " {
                return glued_abbr_anchor(t, m, next, ga);
            }
        }
    }
    // "Ringstr.12": a period and a digit inside the token
    let stem = trim_end_chars(core, ".");
    if !stem.chars().zip(stem.chars().skip(1)).any(|(a, b)| a == '.' && is_regex_digit(b)) {
        return None;
    }
    let gn = Text::new(stem);
    let parts = GLUED_ABBR_NO.find_exact(&gn, 0, gn.len())?;
    let (a1, b1) = parts.group(1)?;
    let (a2, b2) = parts.group(2)?;
    let gna = glued_abbr(gn.sub(a1, b1))?;
    if !matches!(gna, "str" | "gt") || is_year(gn.sub(a2, b2)) || count_after(t, m.start + parts.end) {
        return None;
    }
    // "Ringstr.12": name, type and number in one token; "Solgt.3 igjen" is a participle, as for "gt." above
    let need = if gna == "gt" { Need::Signal } else { Need::Nothing };
    Some(Anchor { start: m.start, min_tokens: 1, need, glued_number: true })
}

/// "Storgt. 5", "Kungsg. 44, Stockholm" ("Hauptstr. 5" is a glued type). "Hamburg. 5 Leute" is a sentence end, so
/// a "g." form needs the house number to end the phrase and a second signal other than a residence verb, which
/// takes the city as often ("Jag bor i Göteborg. 2, kanske 3 år till").
fn glued_abbr_anchor(t: &Text, m: Tok, next: Tok, ga: &str) -> Option<Anchor> {
    let nxt = next.s(t);
    let ne = next.end;
    let tail = t.sub(ne, ne + 4);
    let last = nxt.chars().last();
    let comma = last == Some(',') || tail.starts_with(',');
    let end_ok = last == Some('.')
        || tail.is_empty()
        || tail.starts_with(['\n', ')'])
        || comma
            && (!comma_number(tail)
                || PC_NEXT.find_anchored(t, ne - usize::from(last == Some(',')), t.len()).is_some());
    if ga == "g" && !end_ok {
        return None;
    }
    let need = match ga {
        "g" => Need::SignalBesidesResidence,
        "gt" => Need::Signal,
        _ => Need::Nothing,
    };
    Some(Anchor { start: m.start, min_tokens: 2, need, glued_number: false })
}

/// `,?[ \t]*\d` at the start of `s`: a list of numbers ("12, 14 och 16").
fn comma_number(s: &str) -> bool {
    let s = s.strip_prefix(',').unwrap_or(s);
    trim_start_chars(s, " \t").chars().next().is_some_and(is_regex_digit)
}

/// A suffix type after a capitalised name and before a house number ("Kölcsey utca 63", "Papatya Cad. No:19").
fn suffix_form(t: &Text, toks: &[Tok], i: usize, core: &str, low: &str) -> bool {
    if !(SUFFIX.contains(low) || core == "c.") || i == 0 {
        return false;
    }
    let lower_only = ABBR_LOWER_ONLY.contains(low) || R2_LOWER_ONLY.contains(low);
    let named = first_is(core, is_upper) && !lower_only
        || SUFFIX_LOWER.contains(low) && name_before_type(t, toks, i) && (!lower_only || is_all_lower(core.chars()));
    named
        && !(matches!(low, "u" | "gt") && !core.ends_with('.'))
        && (TR_SUFFIX.contains(low) || house_no_at(t, toks, i + 1))
}

/// The anchor of a suffix type at token `i`: the capitalised name (up to 3 words) before it.
fn suffix_anchor(t: &Text, toks: &[Tok], i: usize, low: &str) -> Option<Anchor> {
    let mut j = i;
    while j > 0 && i - j < 3 {
        let prev = toks[j - 1].s(t);
        let sep = t.sub(toks[j - 1].end, toks[j].start);
        let last = prev.chars().last().unwrap_or(' ');
        if !first_is(prev, is_upper)
            || sep.contains('\n')
            || !sep_ok(sep)
            || ":;)!?,\u{bb}\"'\u{201d}".contains(last)
            || last == '.' && (j < i || prev.chars().count() > 2)
            || ARTICLES.contains(&fold(prev))
        {
            break; // "Kossuth L. utca", not "Höhenmeter." nor "Die Str. 4"
        }
        if reside_before(t, toks[j].start) {
            break; // a capitalised verb that opens the sentence is not the name: "Elan Narva mnt 7"
        }
        j -= 1;
    }
    if j == i {
        return None;
    }
    let start = toks[j].start;
    // a genitive name before a Nordic type is a street ("Olavs gate 6"), "Terminal gate 9" is an airport gate
    let genitive = GENITIVE_TYPES.contains(low) && fold(toks[i - 1].s(t)).ends_with('s');
    let mut need = Need::from(SUFFIX_WEAK.contains(low) && !genitive || ABBR_WEAK.contains(low));
    if need != Need::Nothing
        && SLAVIC_LOCATIVE.contains(low)
        && LOC_PREP.find(t, start.saturating_sub(6), start).is_some()
    {
        need = Need::Nothing; // "na Zagrebačkoj cesti 140": a locative preposition before the name
    }
    if low == "gate" && AIRPORT.is_match_str(&fold(t.sub(sentence_start(t, start), toks[i].end))) {
        return None; // "Boarding skjer ved Værnes gate 35": with a flight in the sentence, an airport gate
    }
    if need != Need::Nothing
        && GENITIVE_TYPES.contains(low)
        && NORDIC_IN.find(t, start.saturating_sub(5), start).is_some()
    {
        need = Need::Nothing; // "mamma bor i Møllenberg gate 12": Norwegian / Danish "i" / "på" + street
    }
    if low == "u"
        && i + 2 < toks.len()
        && first_is(toks[i + 2].s(t), is_upper)
        && toks[i + 1].s(t).chars().last().is_some_and(is_alphanumeric)
        && t.sub(toks[i + 1].end, toks[i + 2].start) == " "
    {
        need = Need::Signal; // German "u." is "und" before a counted noun ("Küche u. 2 Bäder"), not "utca"
    }
    Some(Anchor { start, min_tokens: 2, need, glued_number: false })
}

/// The start of the sentence that holds `pos`: after the last ". ", "! ", "? " or line break before it.
fn sentence_start(t: &Text, pos: usize) -> usize {
    let ch = t.chars();
    let mut best = None;
    for i in (0..pos).rev() {
        let pair = i + 2 <= pos && matches!(ch[i], '.' | '!' | '?') && ch.get(i + 1) == Some(&' ');
        if pair || ch[i] == '\n' {
            best = Some(i);
            break;
        }
    }
    best.map_or(0, |i| i + 1)
}

/// `\w` of the rules: `[\p{L}\p{N}_]` (letters, numbers, the underscore).
fn is_word_char(c: char) -> bool {
    is_alphanumeric(c) || c == '_'
}

/// The number runs (`\d[\w/\-]*`) of `t[a..b]`.
fn number_runs(text: &Text, a: usize, b: usize) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let mut out = vec![];
    let mut i = a;
    while i < b {
        if is_regex_digit(ch[i]) {
            let start = i;
            i += 1;
            while i < b && (is_word_char(ch[i]) || ch[i] == '/' || ch[i] == '-') {
                i += 1;
            }
            out.push((start, i));
        } else {
            i += 1;
        }
    }
    out
}

/// The end of the first number run in `t[a..b]`.
fn first_number_end(t: &Text, a: usize, b: usize) -> Option<usize> {
    number_runs(t, a, b).first().map(|&(_, e)| e)
}

/// The numbers in `t[a..b]` are all years (and there is one).
fn only_years(t: &Text, a: usize, b: usize) -> bool {
    let runs = number_runs(t, a, b);
    !runs.is_empty() && runs.iter().all(|&(s, e)| is_year(trim_end_chars(t.sub(s, e), ".,")))
}

/// A house number at token `k`, or a house-number marker there and the number after it ("cesta č. 1204/7",
/// "Strada X nr. 4", "№3824").
fn house_no_at(t: &Text, toks: &[Tok], k: usize) -> bool {
    let Some(tok) = toks.get(k) else { return false };
    let s = tok.s(t);
    if house_no(s) || s.strip_prefix('\u{2116}').is_some_and(|r| house_no(trim_ws(r))) {
        return true;
    }
    is_house_marker(&fold(trim_end_chars(s, ".:"))) && toks.get(k + 1).is_some_and(|n| house_no(n.s(t)))
}

/// Lowercase "via Rossini 17, ...": a capitalised name, then a house number that ends the phrase; lowercase
/// particles may stand between the type and the name ("via dei Glicini 9", "place de la Bourse 3").
fn named_number(t: &Text, toks: &[Tok], i: usize) -> bool {
    let mut j = i + 1;
    while j < toks.len()
        && j <= i + 2
        && is_all_lower((toks[j].s(t)).chars())
        && PARTICLES.contains(&fold(toks[j].s(t)))
    {
        j += 1;
    }
    if j + 1 >= toks.len() || !first_is(toks[j].s(t), is_upper) {
        return false;
    }
    for tok in toks.iter().take(j + 4).skip(j + 1) {
        let s = tok.s(t);
        if first_is(s, is_digit) {
            let after = t.sub(tok.end, tok.end + 1);
            return is_houseno_shape(s)
                && !is_year(trim_end_chars(s, ".,"))
                && (s.ends_with(['.', ',']) || matches!(after, "" | "," | "\n" | ")"));
        }
        if !first_is(s, is_upper) && !PARTICLES.contains(&fold(s)) {
            return false;
        }
    }
    false
}

/// A capitalised name (or a number: "ul. 3 Maja") right after the street type at token `i`, quotes aside.
fn cap_name_next(t: &Text, toks: &[Tok], i: usize) -> bool {
    let Some(next) = toks.get(i + 1) else { return false };
    let s = trim_start_chars(next.s(t), OPEN_Q);
    first_is(s, is_upper) || first_is(s, is_digit) || s.starts_with('\u{2116}') || title_name(t, toks, i + 1)
}

/// A lowercase title or rank, then a capitalised name, at token `k`: Slavic street names named after a person
/// keep the title in lowercase ("Ul. kneza Miloša 12", "Trg bana Jelačića 3").
fn title_name(t: &Text, toks: &[Tok], k: usize) -> bool {
    let s = toks[k].s(t);
    k + 1 < toks.len()
        && all_alphabetic(s.chars())
        && is_all_lower(s.chars())
        && s.chars().count() >= 3
        && !PARTICLES.contains(&fold(s))
        && first_is(toks[k + 1].s(t), is_upper)
}

/// The third character of `s` is upper case (false for a shorter `s`).
fn third_upper(s: &str) -> bool {
    s.chars().nth(2).is_some_and(is_upper)
}

/// An elided article: `[dlDL]['’]` at the start of `s`.
fn elided(s: &str) -> bool {
    let mut it = s.chars();
    matches!(it.next(), Some('d' | 'l' | 'D' | 'L')) && matches!(it.next(), Some('\'' | '\u{2019}'))
}

/// A capitalised name after the type at token `i`, past lowercase particles ("bd de la Villette").
fn cap_after_particles(t: &Text, toks: &[Tok], i: usize) -> bool {
    for tok in toks.iter().take(i + 5).skip(i + 1) {
        let s = tok.s(t);
        if is_lower_particle(s) || elided(s) && third_upper(s) {
            if third_upper(s) {
                return true;
            }
            continue;
        }
        return first_is(s, is_upper);
    }
    false
}

/// One capital letter (Latin, with the Latin-1 and Latin Extended-A capitals) and a period: a given name
/// abbreviated to its initial.
fn initial_with_period(s: &str) -> bool {
    let mut it = s.chars();
    let cap = it.next().is_some_and(|c| {
        c.is_ascii_uppercase() || ('\u{c0}'..='\u{de}').contains(&c) || ('\u{100}'..='\u{17d}').contains(&c)
    });
    cap && it.next() == Some('.') && it.next().is_none()
}

/// A capitalised name before the lowercase suffix type at token `i`; Hungarian streets named after a person may
/// abbreviate the given name to an initial ("Kossuth L. u. 3.", "Petőfi S. utca 12").
fn name_before_type(t: &Text, toks: &[Tok], i: usize) -> bool {
    is_name(toks[i - 1].s(t)) || i >= 2 && initial_with_period(toks[i - 1].s(t)) && is_name(toks[i - 2].s(t))
}

/// Spanish "C/ Name" or "C/Name": a letter-initial name follows, not "C/C" (cuenta corriente).
fn calle(t: &Text, toks: &[Tok], i: usize) -> bool {
    let core = toks[i].s(t);
    let name = if core.chars().count() > 2 { &core[2..] } else { toks.get(i + 1).map_or("", |n| n.s(t)) };
    let first = name.chars().next();
    name.chars().count() >= 2
        && first.is_some_and(is_alphabetic)
        && first.is_some_and(|c| is_upper(c) || !char_has_case(c))
}

/// The street type at token `i` is followed (after particles only) by a number or a lone letter, not by a name:
/// "Plaza 4 de la liga", "Camino en 12 pasos", "Corso 2 di chimica", "طريق 7", "सेक्टर 11".
fn bare_prefix(t: &Text, toks: &[Tok], i: usize) -> bool {
    let core = toks[i].s(t);
    if core.starts_with("C/") && core.chars().count() > 2 {
        return false;
    }
    let prev = if i > 0 { toks[i - 1].s(t) } else { "" };
    let nxt = toks.get(i + 1).map_or("", |n| n.s(t));
    let low = fold(trim_end_chars(core, "."));
    if first_is(prev, is_upper)
        && all_alphabetic(prev.chars())
        && prev.chars().count() >= 3
        && !ARTICLES.contains(&fold(prev))
        && first_is(nxt, is_digit)
        && !(PREFIX.dot_only.contains(&low) && !SUFFIX.contains(&low))
    {
        // part of the name is written before the type: "Karlovo náměstí 8", "Gran Vía 17"; not before an
        // abbreviation that only opens a name ("Bd. Haussmann"): "Siehe Bd. 2" is a volume
        return false;
    }
    let close = format!("{TRAIL}{CLOSE_Q},\u{60c}");
    for k in (i + 1)..(i + 5).min(toks.len()) {
        let s = trim_end_chars(trim_start_chars(toks[k].s(t), OPEN_Q), &close);
        if s.is_empty() {
            return true;
        }
        if is_lower_particle(s) {
            continue;
        }
        if elided(s) && s.chars().nth(2).is_some_and(is_letter) {
            return !third_upper(s); // "Place d'Italie", "Rue l'Abbé"
        }
        if first_is(s, is_digit) || s.starts_with('#') || s.chars().count() == 1 || COUNT_WORDS.contains(&fold(s)) {
            return true;
        }
        // a name: capitalised, or in a caseless script, or lowercase after a type written in lowercase in its
        // language ("calle mayor 12"); a type that is a street type only after a house number ("27 place des
        // Vosges") is followed by a particle or a capitalised name, not "3 place zabaw" (Polish playgrounds)
        if (PREFIX.cap_name.contains(&low) || low == "ul") && title_name(t, toks, k) {
            return false; // "Ul. kneza Miloša 12"
        }
        return !(first_is(s, is_upper) || !has_case(s) || first_is(core, is_lower) && lexicon::prefix_lower_ok(&low));
    }
    true
}

static EN_STREET: LazyLock<Rx> = rule!("address.en_street");
static EN_QTY_BEFORE: LazyLock<Rx> = rule!("address.en_qty_before");
static EN_PLURAL_NEXT: LazyLock<Rx> = rule!("address.en_plural_next");

/// The USPS street suffixes as [`EN_STREET`] spells them ("Street", "Ave").
static USPS_TITLES: LazyLock<AhoCorasick> = LazyLock::new(|| {
    let titles: Vec<String> = USPS.iter().map(|w| title_case(w)).collect();
    AhoCorasick::builder().kind(Some(AhoCorasickKind::DFA)).build(titles).expect("the USPS suffixes build an automaton")
});

fn title_case(w: &str) -> String {
    let mut it = w.chars();
    it.next().map(|c| c.to_uppercase().chain(it).collect()).unwrap_or_default()
}

/// Whether `t` has a USPS suffix as a whole word after a space, tab or line break: every [`EN_STREET`] match ends
/// with one, so a text without one needs no search.
fn has_usps_suffix(t: &Text) -> bool {
    let s = t.as_str();
    USPS_TITLES.find_overlapping_iter(s).any(|m| {
        let before = s[..m.start()].chars().next_back();
        let after = s[m.end()..].chars().next();
        matches!(before, Some(' ' | '\t' | '\n')) && !after.is_some_and(is_word_char)
    })
}

/// English streets, house number first: `<number> <Words> <USPS suffix>` ("221B Baker Street", "12 Oak Lane").
pub(super) fn usps_streets(t: &Text) -> Vec<Span> {
    let mut spans = vec![];
    if !has_usps_suffix(t) {
        return spans;
    }
    for m in EN_STREET.find_all(t, 0, t.len()) {
        if number_after(t, m.end).is_some_and(is_year) {
            continue; // a year after the suffix: a release / edition name, not a house number first
        }
        let num_end = leading_number_end(t, m.start);
        if count_after(t, num_end) {
            continue; // "100 GB Shared Drive", "5 Day Hiking Trail": a quantity, not a house number
        }
        let run = extend_right(t, m.start, 30);
        let suffix = fold(crate::util::split_ws(trim_end_chars(m.as_str(t), ".")).last().copied().unwrap_or_default());
        let number = t.sub(m.start, num_end);
        // weak: a route / product word ("Hiking Trail"), a model year first ("2004 Ford Lake Drive"), or a count of
        // named things ("Order 3 Abbey Road posters")
        let weak = USPS_WEAK.contains(&suffix)
            || is_year(number)
            || EN_QTY_BEFORE.find(t, m.start.saturating_sub(24), m.start).is_some()
                && EN_PLURAL_NEXT.find_anchored(t, m.end, t.len()).is_some();
        spans.push(Span { start: m.start, end: run.edge.max(m.end), need: Need::from(weak) });
    }
    spans
}

/// The number right after `pos` (spaces aside) within 8 characters, when a word boundary ends it.
fn number_after(t: &Text, pos: usize) -> Option<&str> {
    let ch = t.chars();
    let end = (pos + 8).min(ch.len());
    let mut i = pos;
    while i < end && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    let a = i;
    while i < end && is_regex_digit(ch[i]) {
        i += 1;
    }
    (i > a && (i == end || !is_word_char(ch[i]))).then(|| t.sub(a, i))
}

/// The end of the house number at `start`: its digits and one ASCII letter ("221B").
fn leading_number_end(t: &Text, start: usize) -> usize {
    let ch = t.chars();
    let mut i = start;
    while i < ch.len() && is_regex_digit(ch[i]) {
        i += 1;
    }
    if i < ch.len() && ch[i].is_ascii_alphabetic() {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests;
