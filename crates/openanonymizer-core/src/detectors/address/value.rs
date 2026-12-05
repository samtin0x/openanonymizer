//! Where a field value ends: at a hard stop (a field separator, a bracket, another label), at a sentence end or
//! after 14 tokens, with one continuation line for a postcode and city.

use super::lexicon::ABBREV;
use super::words::{glued_abbr, is_letter};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{first_is, is_alphabetic, is_alphanumeric, is_digit, is_space, is_upper};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::trim_end_chars;
use std::sync::LazyLock;

static HARD_STOP: LazyLock<Rx> = rule!("address.hard_stop");
static NEXT_LINE_OK: LazyLock<Rx> = rule!("address.next_line_ok");

/// The end of a field value that starts at `a`: up to a hard stop (a field separator, a bracket, another label),
/// a sentence end, or 14 tokens; one continuation line with a postcode and city is kept.
pub(super) fn value_end(t: &Text, a: usize) -> usize {
    let seg = Text::new(t.sub(a, a + 160));
    let sc = seg.chars();
    let stop = HARD_STOP.find(&seg, 0, seg.len());
    let mut cut = stop.as_ref().map_or(seg.len(), |m| m.start);
    if sc.first() == Some(&'(') {
        if let Some(close) = sc.iter().position(|&c| c == ')').filter(|&k| k > 0) {
            cut = close;
        }
    }
    if let Some(d) = sentence_end(&seg, cut) {
        cut = d;
    }
    if let Some(m) = &stop {
        if sc.get(m.start) == Some(&'\n') && cut == m.start {
            if let Some(nl) = NEXT_LINE_OK.find_anchored(&seg, m.start + 1, seg.len()) {
                cut = nl.end; // one continuation line: postcode / city
            }
        }
    }
    let toks = token_ends(sc, cut);
    if toks.len() > 14 {
        cut = toks[13];
    }
    let v = trim_end_chars(seg.sub(0, cut), " ,.:;-\u{2013}\u{2014}\n\t");
    a + v.chars().count()
}

/// The end of each whitespace-separated token of `ch[..cut]`.
fn token_ends(ch: &[char], cut: usize) -> Vec<usize> {
    let mut out = vec![];
    let mut i = 0;
    while i < cut {
        if is_space(ch[i]) {
            i += 1;
            continue;
        }
        while i < cut && !is_space(ch[i]) {
            i += 1;
        }
        out.push(i);
    }
    out
}

/// The first sentence end in `seg[..cut]`: "!" or "?", or a period after a long word that is not an abbreviation,
/// or after a number and before a capitalised word ("... 0483 Oslo. Telefon ..."; not "ul. Lesnaya", "Cad.
/// No:19", "7. 2. em.").
fn sentence_end(seg: &Text, cut: usize) -> Option<usize> {
    let ch = seg.chars();
    for d in 0..cut {
        if !matches!(ch[d], '.' | '!' | '?') || !(d + 1 == cut || is_space(ch[d + 1])) {
            continue;
        }
        if ch[d] != '.' {
            return Some(d);
        }
        let word = last_token(seg, d);
        let nxt = next_word(seg, d + 1, cut);
        let long_word = word.chars().count() >= 4
            && first_is(word, is_alphabetic)
            && !ABBREV.contains(&fold(word))
            && !word.ends_with('.')
            && !matches!(glued_abbr(word), Some("str" | "gt"));
        let number_then_name = word.chars().last().is_some_and(is_digit)
            && nxt.chars().count() >= 3
            && first_is(nxt, is_upper)
            && !ABBREV.contains(&fold(nxt));
        if long_word || number_then_name {
            return Some(d);
        }
    }
    None
}

/// `(\S+)$` of `seg[..end]`: the last token, a final line break aside.
fn last_token(seg: &Text, end: usize) -> &str {
    let ch = seg.chars();
    let mut e = end;
    if e > 0 && ch[e - 1] == '\n' {
        e -= 1;
    }
    let mut s = e;
    while s > 0 && !is_space(ch[s - 1]) {
        s -= 1;
    }
    seg.sub(s, e)
}

/// `\s+([^\W\d_][\w\-]*)` at `pos`, within `..cut`.
fn next_word(seg: &Text, pos: usize, cut: usize) -> &str {
    let ch = seg.chars();
    let mut i = pos;
    while i < cut && is_space(ch[i]) {
        i += 1;
    }
    if i == pos || i >= cut || !is_letter(ch[i]) {
        return "";
    }
    let s = i;
    i += 1;
    while i < cut && (is_alphanumeric(ch[i]) || ch[i] == '_' || ch[i] == '-') {
        i += 1;
    }
    seg.sub(s, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_ends_at_a_sentence_or_a_field() {
        let t = Text::new("Kerkstraat 8 | Tel 5");
        assert_eq!(value_end(&t, 0), 12);
        let t = Text::new("Storgata 5, 0483 Oslo. Telefon 22");
        assert_eq!(t.sub(0, value_end(&t, 0)), "Storgata 5, 0483 Oslo");
        let t = Text::new("ul. Lesnaya 5");
        assert_eq!(value_end(&t, 0), 13, "an abbreviation's period");
    }
}
