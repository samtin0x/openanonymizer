//! Labelled addresses: the value of an address field ("Adresse:", "Anschrift:", "住所：", "주소:", "`home_address`
//! is"), of a street field ("Street: Baker Street", "Ulice: Lipová"), or after a phrase that introduces one
//! ("wohnhaft in", "bosatt på", "по адресу", "przy ulicy"), when the value looks like an address.
use super::lexicon::{
    self, ABBR_LOWER_ONLY, CJK_LOCAL, CJK_MARK, CLOCK, EXCL_CJK, EXCL_LABEL, EXCL_PREV, EXCL_WORD, HE_PREFIX, PHRASES,
    PLACEHOLDERS, PROSE_OK, STREET_PREPS, STREET_WORD_PREPS, TYPED_LABELS, UNIT_FLOOR, USPS, WEAK_PREPS,
};
use super::postal::POSTCODE_STRONG;
use super::signals::{count_after, second_signal};
use super::tokens::{OPEN_Q, TRAIL};
use super::value::value_end;
use super::words::glued;
use crate::matching::{is_regex_digit, Rx, RxMatch};
use crate::rule;
use crate::text::chars::{
    char_has_case, first_is, has_case, is_alphabetic, is_alphanumeric, is_digit, is_space, is_upper,
};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{split_ws, trim_chars, trim_end_chars, trim_ws};
use std::sync::LazyLock;

static STREET_LABEL: LazyLock<Rx> = rule!("address.street_label");
static STREET_LABEL_GATE: LazyLock<Rx> = rule!("address.street_label_gate");
static WEAK_LABEL: LazyLock<Rx> = rule!("address.weak_label");
pub(super) static LABEL_STEM: LazyLock<Rx> = rule!("address.label_stem");
static LABEL_WORD: LazyLock<Rx> = rule!("address.label_word");
static LABEL_CJK: LazyLock<Rx> = rule!("address.label_cjk");
static LABEL_START: LazyLock<Rx> = rule!("address.label_start");
static SEP: LazyLock<Rx> = rule!("address.sep");
static CJK_SEP: LazyLock<Rx> = rule!("address.cjk_sep");
static TH_LABEL_TAIL: LazyLock<Rx> = rule!("address.th_label_tail");
static EXCL_QUAL: LazyLock<Rx> = rule!("address.excl_qual");
static CAP_NUMBER: LazyLock<Rx> = rule!("address.cap_number");
static CAP_WORDS: LazyLock<Rx> = rule!("address.cap_words");
static CAP_NUMBER_MARKED: LazyLock<Rx> = rule!("address.cap_number_marked");
static CAP_HOUSE_SHAPE: LazyLock<Rx> = rule!("address.cap_house_shape");
static PHONE_ONLY: LazyLock<Rx> = rule!("address.phone_only");
static IP: LazyLock<Rx> = rule!("address.ip");
static HEX: LazyLock<Rx> = rule!("address.hex");
static MASKED: LazyLock<Rx> = rule!("address.masked");
static HAN_HANGUL: LazyLock<Rx> = rule!("address.han_hangul");
static CJK_NUMERAL: LazyLock<Rx> = rule!("address.cjk_numeral");
static TITLE: LazyLock<Rx> = rule!("address.title");
static SEAT: LazyLock<Rx> = rule!("address.seat");
static CAMEL_PART: LazyLock<Rx> = rule!("address.camel_part");
static STREET_SCRIPT: LazyLock<Rx> = rule!("address.street_script");
static FIRST_NUMBER: LazyLock<Rx> = rule!("address.first_number");
static HOUSE_FIELD: LazyLock<Rx> = rule!("address.house_field");

/// The spans of labelled values in `t`; `f` is its folded form.
pub(super) fn labelled(t: &Text, f: &Text) -> Vec<(usize, usize)> {
    let mut spans = street_labels(t, f);
    for m in WEAK_LABEL.find_all(f, 0, f.len()) {
        if let Some(s) = SEP.find_anchored(t, m.end, t.len()).filter(|s| s.end > m.end) {
            let b = value_end(t, s.end);
            if b > s.end && addressy(t.sub(s.end, b), true, true) {
                spans.push((s.end, b));
            }
        }
    }
    spans.extend(address_labels(t, f));
    spans.extend(phrases(t, f));
    if t.chars().iter().any(|&c| matches!(c, '\u{e00}'..='\u{e7f}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}')) {
        spans.extend(cjk_labels(t));
    }
    spans
}

/// Street-name fields: "Street: Baker Street", "Ulice: Lipová" (with a house-number field near it).
pub(super) fn street_labels(t: &Text, f: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    if !STREET_LABEL_GATE.is_match(f) {
        return spans;
    }
    for m in STREET_LABEL.find_all(f, 0, f.len()) {
        let label = m.named("w").map_or("", |(a, b)| f.sub(a, b));
        let b = street_label_value(t, m.end, label);
        if b > m.end {
            spans.push((m.end, b));
        }
    }
    spans
}

/// Address labels ("Adresse:", "Anschrift :", "home address is", "адрес:"), not e-mail, IP, memory or wallet ones.
fn address_labels(text: &Text, folded: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    for (la, lb) in label_words(folded) {
        let word = folded.sub(la, lb);
        let prev = split_ws(folded.sub(la.saturating_sub(20), la)).last().copied().unwrap_or_default();
        if EXCL_WORD.iter().any(|x| word.contains(x.as_str()) || prev.contains(x.as_str()))
            || EXCL_PREV.contains(prev)
            || prev == "e" && word.starts_with("post")
        {
            continue;
        }
        let Some(s) = SEP.find_anchored(text, lb, text.len()).filter(|s| s.end > lb) else { continue };
        if EXCL_LABEL.contains(word) || EXCL_QUAL.find(folded, lb, s.end).is_some() {
            continue; // "Adresse du registre :", "Adres rejestru:", a pointer label
        }
        let mut a = s.end;
        if let Some(nl) = LABEL_START.find_anchored(text, a, text.len()) {
            // "Wohnort:\nBaujahr: 1998": the next line is another field, unless it is a street field
            let next = fold(nl.as_str(text));
            let next = trim_end_chars(&next, " \t:\u{ff1a}");
            if !lexicon::is_street_type(next) && !LABEL_STEM.is_match_str(next) {
                continue;
            }
            a = nl.end;
        }
        let b = value_end(text, a);
        if b > a && addressy(text.sub(a, b), false, false) {
            spans.push((a, b));
        }
    }
    spans
}

/// The values after the phrases that introduce an address ("wohnhaft in", "bosatt på", "по адресу").
fn phrases(t: &Text, f: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    for (e, p) in preps(f) {
        let mut a = e;
        while a < t.len() && matches!(t.ch(a), ' ' | '\t' | ':') {
            a += 1;
        }
        let mut b = value_end(t, a);
        let weak = WEAK_PREPS.contains(&p);
        if weak {
            b = street_head_end(t, a, b); // the street evidence must come right after the verb
        }
        if b <= a {
            continue;
        }
        if addressy(t.sub(a, b), true, weak) {
            spans.push((a, b));
        } else if STREET_PREPS.contains(&p) {
            if let Some(c) = CAP_NUMBER.find_anchored(t, a, b) {
                if !first_number_counts(t.sub(a, b)) && cap_number_ok(t, &p, &c) {
                    spans.push((a, c.end)); // "na adresi Дунавска broj 7", "przy ulicy Lipowa numer 14"
                }
            }
        }
    }
    spans
}

/// CJK, Korean and Thai address labels ("住所：", "주소:", "ที่อยู่").
fn cjk_labels(t: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    for m in LABEL_CJK.find_all(t, 0, t.len()) {
        let near = fold(t.sub(m.start.saturating_sub(6), m.end + 4));
        if EXCL_CJK.iter().any(|x| near.contains(x.as_str())) {
            continue;
        }
        let thai = ('\u{e00}'..='\u{e7f}').contains(&t.ch(m.start));
        let s = if thai && !matches!(t.sub(m.end, m.end + 1), ":" | "\u{ff1a}" | " " | "\t" | "\n") {
            // Thai has no word spaces: "ที่ตั้งใจ" (intended) is not a label; "ที่อยู่ตามทะเบียนบ้านคือ 17/2 ..." is
            match TH_LABEL_TAIL.find_anchored(t, m.end, t.len()) {
                Some(th) => th,
                None => continue,
            }
        } else {
            CJK_SEP.find_anchored(t, m.end, t.len()).expect("every part of the separator is optional")
        };
        let a = s.end;
        if LABEL_CJK.find_anchored(t, a, t.len()).is_some() {
            continue; // "배송지 주소는 ...", "本社所在地": the next label takes it
        }
        let b = value_end(t, a);
        if b > a && addressy(t.sub(a, b), false, false) {
            spans.push((a, b));
        }
    }
    spans
}

/// The label words of `f`: the words holding an address stem ("Leveringsadresse", "home address"), then the
/// whole-word labels ("cím", "адрес", "כתובת", "पता").
fn label_words(f: &Text) -> Vec<(usize, usize)> {
    let ch = f.chars();
    let mut out: Vec<(usize, usize)> = vec![];
    for m in LABEL_STEM.find_all(f, 0, f.len()) {
        let (mut a, mut b) = (m.start, m.end);
        while a > 0 && ch[a - 1].is_ascii_lowercase() {
            a -= 1;
        }
        while b < ch.len() && ch[b].is_ascii_lowercase() {
            b += 1;
        }
        if out.last() != Some(&(a, b)) {
            out.push((a, b));
        }
    }
    out.extend(LABEL_WORD.find_all(f, 0, f.len()).into_iter().map(|m| (m.start, m.end)));
    out
}

/// (end offset, phrase) of every phrase of the folded text that introduces an address: a phrase starts at a word
/// (a run of characters other than whitespace and `,،.:;!?()"'|=`) and ends at the text end, a space, a tab or ":".
fn preps(f: &Text) -> Vec<(usize, String)> {
    let ch = f.chars();
    let breaks = |c: char| {
        matches!(c, ',' | '\u{60c}' | '.' | ':' | ';' | '!' | '?' | '(' | ')' | '"' | '\'' | '|' | '=') || is_space(c)
    };
    let mut out = vec![];
    let mut i = 0;
    while i < ch.len() {
        if breaks(ch[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < ch.len() && !breaks(ch[i]) {
            i += 1;
        }
        let Some(cands) = PHRASES.starting_with(f.sub(start, i)) else { continue };
        for p in cands {
            let e = start + p.len();
            if ch.get(start..e) == Some(p.as_slice()) && (e == ch.len() || matches!(ch[e], ' ' | '\t' | ':')) {
                out.push((e, p.iter().collect()));
                break;
            }
        }
    }
    out
}

/// After a street / address phrase, a capitalised name and a number ([`CAP_NUMBER`]): the number is not a count
/// ("Podpora 24 hodin"), and a one-word name after "at the address" needs a second signal: a house-number marker
/// ("Дунавска broj 7"), a house-number shape ("Kuuse 3/1", "Hlavná 25A"), or the usual signals around a street.
fn cap_number_ok(t: &Text, p: &str, c: &RxMatch) -> bool {
    if count_after(t, c.end) {
        return false;
    }
    if STREET_WORD_PREPS.contains(p) {
        return true;
    }
    let v = Text::new(c.as_str(t));
    if CAP_WORDS.find_anchored(&v, 0, v.len()).is_some_and(|h| split_ws(h.as_str(&v)).len() >= 2) {
        return true;
    }
    if CAP_NUMBER_MARKED.find(&v, 0, v.len()).is_some() {
        return true;
    }
    if trailing_number(v.as_str()).is_some_and(|n| CAP_HOUSE_SHAPE.is_match_at_start(n)) {
        return true;
    }
    second_signal(t, c.start, c.end, true)
}

/// The number that ends `s` (`\d[\w\-–/]*$`): from the first digit of the trailing run of word characters,
/// hyphens, dashes and slashes.
fn trailing_number(s: &str) -> Option<&str> {
    let body = s.strip_suffix('\n').unwrap_or(s);
    let in_class = |c: char| is_alphanumeric(c) || c == '_' || c == '-' || c == '\u{2013}' || c == '/';
    let run_start = body.char_indices().rev().take_while(|&(_, c)| in_class(c)).last().map(|(i, _)| i)?;
    let rel = body[run_start..].find(is_regex_digit)?;
    Some(&body[run_start + rel..])
}

/// End of the address-shaped head of `t[a..b]`: house numbers, capitalised names, particles and street / unit
/// words, up to the first other lowercase word ("office at 221B Baker Street, London" -> all of it; "office at 6
/// and took Station Road home" -> "6"). A clock time ends it at once ("moved to 4 pm", "office at 9:30").
fn street_head_end(text: &Text, a: usize, b: usize) -> usize {
    let strip_chars = format!("{TRAIL}{OPEN_Q},");
    let close = format!("{TRAIL},");
    let mut end = a;
    let ch = text.chars();
    let mut i = a;
    while i < b {
        while i < b && is_space(ch[i]) {
            i += 1;
        }
        if i >= b {
            break;
        }
        let s = i;
        while i < b && !is_space(ch[i]) {
            i += 1;
        }
        let tok = text.sub(s, i);
        let core = trim_chars(tok, &strip_chars);
        if core.is_empty() {
            continue;
        }
        let low = fold(core);
        if first_is(core, is_digit) {
            if core.contains(':') || CLOCK.contains(trim_end_chars(&low, ".")) || end == a && tok.ends_with(',') {
                break; // a clock time, or "at 9, Market Street was jammed"
            }
            if word_after(text, i, b).is_some_and(|word| CLOCK.contains(&fold(trim_end_chars(word, ".,")))) {
                break; // "5 pm", "9 Uhr"
            }
        } else if !(first_is(core, is_upper) || !has_case(core) || PROSE_OK.contains(&low)) {
            break;
        }
        end = s + trim_end_chars(tok, &close).chars().count();
    }
    end
}

/// `[ \t]*([^\s,;]+)` at `pos`, within `..b`.
fn word_after(t: &Text, pos: usize, b: usize) -> Option<&str> {
    let ch = t.chars();
    let mut i = pos;
    while i < b && matches!(ch[i], ' ' | '\t') {
        i += 1;
    }
    let s = i;
    while i < b && !is_space(ch[i]) && ch[i] != ',' && ch[i] != ';' {
        i += 1;
    }
    (i > s).then(|| t.sub(s, i))
}

/// A street word in `v`: a street type or suffix word, a Hebrew prefixed type, a glued type, a CJK street marker,
/// or a Thai / Korean street word.
pub(super) fn has_street(v: &str) -> bool {
    let f = fold(v);
    let vf = f.replace(',', " ");
    let vo = v.replace(',', " ");
    for (tok, orig) in split_ws(&vf).into_iter().zip(split_ws(&vo)) {
        let w = trim_chars(tok, ".:;()");
        if ABBR_LOWER_ONLY.contains(w) && !crate::text::chars::is_all_lower(orig.chars()) {
            continue; // "Friday PST 9", "Appendix G. 12": a time zone or a letter, not "Pärnu pst 12"
        }
        let mut it = w.chars();
        let he = it.next().is_some_and(|c| HE_PREFIX.has(c)) && lexicon::is_street_type(it.as_str());
        if lexicon::is_street_word(w) || he {
            return true;
        }
    }
    split_ws(v).into_iter().any(|w| glued(trim_end_chars(w, ".,")))
        || v.chars().any(|c| CJK_MARK.has(c))
        || STREET_SCRIPT.is_match_str(v)
}

/// A whole address typed without spaces ("RuaAugusta12Andar3Lisboa1100044"): one token with a digit, three capitals
/// and a street-type or unit word among its parts.
fn camel_street(tok: &str) -> bool {
    if tok.chars().count() < 12 || !tok.chars().any(is_digit) || tok.chars().filter(|&c| is_upper(c)).count() < 3 {
        return false;
    }
    let t = Text::new(tok);
    CAMEL_PART.find_all(&t, 0, t.len()).iter().any(|p| {
        let part = p.as_str(&t);
        let f = fold(part);
        lexicon::is_street_word(&f) || UNIT_FLOOR.contains(&f) || USPS.contains(&part.to_lowercase())
    })
}

/// The first number of `v` is a quantity: "3,2 miljoonaa", "8 300 obyvatel", "16 bytes".
pub(super) fn first_number_counts(v: &str) -> bool {
    let t = Text::new(v);
    FIRST_NUMBER.find(&t, 0, t.len()).is_some_and(|m| count_after(&t, m.end))
}

/// CJK localities in a value without a number: at least two, one of them a region, near the start, in a short
/// value that is not prose ("上海市徐汇区漕溪路").
fn cjk_place(v: &str) -> bool {
    let chars: Vec<char> = v.chars().collect();
    let first = chars.iter().position(|&c| CJK_LOCAL.has(c)).unwrap_or(99);
    let regions = chars.iter().any(|&c| "省府県縣县市区區".contains(c));
    let mut locals: Vec<char> = chars.iter().copied().filter(|&c| CJK_LOCAL.has(c)).collect();
    locals.sort_unstable();
    locals.dedup();
    locals.len() >= 2 && regions && chars.len() <= 40 && first <= 5 && !v.contains('的')
}

/// Whether the field value `v` looks like an address. `prep`: after an introducing phrase, where the value needs a
/// number and a street word or postcode (or, unless `strict`, three tokens with a comma and a place name).
pub(super) fn addressy(v: &str, prep: bool, strict: bool) -> bool {
    let f = fold(v);
    if v.is_empty() || v.contains('@') || f.contains("http") || f.contains("www.") || f.contains("redact") {
        return false;
    }
    let vt = Text::new(v);
    let found = |rx: &Rx| rx.find(&vt, 0, vt.len()).is_some();
    if found(&IP) || PHONE_ONLY.find_exact(&vt, 0, vt.len()).is_some() {
        return false;
    }
    // a memory / register value, a clock time, a count of people or bytes: not an address
    if found(&HEX) || first_number_counts(v) {
        return false;
    }
    let digit = v.chars().any(is_digit) || found(&MASKED);
    if !digit && found(&HAN_HANGUL) && !found(&CJK_NUMERAL) {
        return cjk_place(v);
    }
    let toks = split_ws(v);
    let street = has_street(v);
    let caseless = !v.chars().filter(|&c| is_alphabetic(c)).any(char_has_case);
    let prose = toks
        .iter()
        .filter(|w| {
            w.is_ascii()
                && crate::text::chars::all_alphabetic(w.chars())
                && crate::text::chars::is_all_lower(w.chars())
                && w.len() >= 3
                && !PROSE_OK.contains(&fold(w))
        })
        .count();
    if prose > 2 && !street || prose > 4 {
        return false;
    }
    let named = caseless || found(&TITLE);
    if prep {
        return digit && (street || found(&POSTCODE_STRONG) || !strict && toks.len() >= 3 && v.contains(',') && named);
    }
    if digit {
        if toks.len() == 1 {
            return street || caseless && v.chars().count() >= 6 || camel_street(v);
        }
        if SEAT.find_anchored(&vt, 0, vt.len()).is_some() && !street {
            return false; // "Sitz: 22A Gang": a seat
        }
        return street || found(&POSTCODE_STRONG) || named;
    }
    // a street name alone after an address label: "Baker Street", or one glued word ("Adresse: Molenstraat")
    street
        && (caseless
            || toks.len() >= 2 && toks.iter().filter(|w| first_is(w, is_upper)).count() >= 2
            || toks.len() == 1 && glued(trim_end_chars(v, ".,")))
}

/// A place name: 2 to 60 characters with a letter, capitalised or in a caseless script.
pub(super) fn place_name(v: &str) -> bool {
    let v = trim_ws(v);
    let n = v.chars().count();
    (2..=60).contains(&n) && v.chars().any(is_alphabetic) && first_is(v, |c| is_upper(c) || !char_has_case(c))
}

/// End of a street-name value at `a` (`label`: the folded label word): to the end of the line or cell, at most 6
/// words, every word capitalised, a number, a particle or a street word; a street type of its own, or a
/// house-number field near it.
pub(super) fn street_label_value(text: &Text, a: usize, label: &str) -> usize {
    let ch = text.chars();
    let mut end = a;
    while end < ch.len() && end - a < 60 && !"\n|;,<>\"'\u{bb}\u{201c}\u{201d})".contains(ch[end]) {
        end += 1;
    }
    if end - a < 2 {
        return a;
    }
    let value = trim_end_chars(text.sub(a, end), " \t.,");
    let words = split_ws(value);
    if words.is_empty()
        || words.len() > 6
        || !place_name(value)
        || !words[0].chars().any(is_alphabetic)
        || PHONE_ONLY.is_full_match(value)
        || value.contains('@')
    {
        return a;
    }
    // a name, not a note ("as above", "see delivery address")
    if !words.iter().all(|word| {
        first_is(word, is_upper) || word.chars().any(is_digit) || PROSE_OK.contains(&fold(trim_chars(word, ".,")))
    }) {
        return a;
    }
    // A capitalised word alone is as often a placeholder ("Street: None", "Rua: Desconhecida"): the value needs a
    // street type of its own or a house-number / postcode field of the same record on a neighbouring line
    let fw: Vec<String> = words.iter().map(|word| fold(trim_chars(word, ".,"))).collect();
    if fw.len() == 1 && PLACEHOLDERS.contains(&fw[0]) {
        return a;
    }
    let typed = words.len() > 1 && fw.iter().any(|word| lexicon::is_street_word(word))
        || words.iter().any(|word| glued(trim_chars(word, ".,")));
    let n = value.chars().count();
    if !typed && (TYPED_LABELS.contains(label) || !house_field_near(text, a, a + n)) {
        return a;
    }
    a + n
}

/// A house-number or postcode field within two lines before or after `t[a..b]`.
fn house_field_near(t: &Text, a: usize, b: usize) -> bool {
    let len = t.len();
    // the last line break before `end`
    let rfind = |end: usize| t.line_start(end.min(len)).checked_sub(1);
    // the line break two lines up (None: the text start is nearer)
    let mut ls = rfind(a);
    for _ in 0..2 {
        match ls {
            Some(k) if k > 0 => ls = rfind(k),
            _ => break,
        }
    }
    let mut le = b;
    for _ in 0..3 {
        le = t.line_end((le + 1).min(len));
        if le == len {
            break;
        }
    }
    let start = ls.map_or(0, |k| k + 1);
    let window = Text::from(fold(t.sub(start, le)));
    HOUSE_FIELD.find(&window, 0, window.len()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(s: &str) -> Vec<String> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        labelled(&t, &f).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
    }

    #[test]
    fn an_address_label_takes_its_value() {
        assert_eq!(labels("Adresse: Lindenweg 4, 10115 Berlin. Telefon folgt"), ["Lindenweg 4, 10115 Berlin"]);
        assert_eq!(labels("Anschrift :\nKastanienallee 12"), ["Kastanienallee 12"]);
        assert!(labels("E-Mail-Adresse: a.b@example.org").is_empty());
        assert!(labels("IP address: 10.0.0.1").is_empty());
        assert!(labels("Adresse du registre : 0x1F").is_empty());
    }

    #[test]
    fn a_street_label_takes_a_street_name() {
        assert_eq!(labels("Street: Oakfield Road"), ["Oakfield Road"]);
        assert!(labels("Street: None").is_empty(), "a placeholder");
        assert!(labels("Street: Flooded").is_empty(), "no street type under an English label");
        assert_eq!(labels("Ulice: Lipov\u{e1}\n\u{10c}\u{ed}slo domu: 12"), ["Lipov\u{e1}"]);
    }

    #[test]
    fn phrases_that_introduce_an_address() {
        assert_eq!(labels("Er ist wohnhaft in Lindenweg 4, Berlin"), ["Lindenweg 4, Berlin"]);
        assert!(labels("moved to 4 pm, Room 7").is_empty(), "a clock time");
        assert_eq!(labels("mieszka przy ulicy Lipowa numer 14"), ["Lipowa numer 14"]);
    }

    #[test]
    fn cjk_labels_and_places() {
        assert_eq!(
            labels("\u{4f4f}\u{6240}\u{ff1a}\u{6771}\u{4eac}\u{90fd}\u{6e2f}\u{533a}1-2-3"),
            ["\u{6771}\u{4eac}\u{90fd}\u{6e2f}\u{533a}1-2-3"]
        );
        assert!(labels("\u{90ae}\u{7bb1}\u{5730}\u{5740}\u{ff1a}abc").is_empty(), "an e-mail address label");
    }

    #[test]
    fn addressy_values() {
        assert!(addressy("Lindenweg 4", false, false));
        assert!(addressy("Baker Street", false, false));
        assert!(!addressy("see figure 9 in the appendix of the report", false, false));
        assert!(!addressy("+34 600 000 000", false, false), "a phone number");
        assert!(!addressy("16 bytes", false, false), "a count");
        assert!(!addressy("22A Gang", false, false), "a seat");
        assert!(addressy("RuaAugusta12Andar3Lisboa", false, false), "a camel-case address");
        assert_eq!(trailing_number("Kuuse 3/1"), Some("3/1"));
        assert_eq!(trailing_number("Kuuse"), None);
    }
}
