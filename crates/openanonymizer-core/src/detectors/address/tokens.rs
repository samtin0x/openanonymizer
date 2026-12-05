//! The tokens of a text (runs between whitespace and commas) and the street runs built from them: from an anchor,
//! consume address-like tokens to the right or to the left.
use super::lexicon::{SUFFIX, UNIT_WORDS};
use super::words::{abbrev, classify, glued_abbr, initials, is_num_token, Kind};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::{all_digits, first_is, is_digit, is_space, is_upper};
use crate::text::fold::fold;
use crate::text::Text;
use crate::util::{trim_end_chars, trim_start_chars};
use std::sync::LazyLock;

static DATE: LazyLock<Rx> = rule!("address.date");
static ROMAN_FLOOR: LazyLock<Rx> = rule!("address.roman_floor");
static LABEL_END: LazyLock<Rx> = rule!("address.label_end");

/// Punctuation that may close a token.
pub(super) const TRAIL: &str = ".;:!?)\u{bb}\"'\u{201d}";
/// [`TRAIL`] without the period.
pub(super) const TRAIL_NODOT: &str = ";:!?)\u{bb}\"'\u{201d}";
/// Quotes that open a quoted street name.
pub(super) const OPEN_Q: &str = "\"\u{201e}\u{ab}\u{201c}'";
/// Quotes that close it.
pub(super) const CLOSE_Q: &str = "\"\u{201c}\u{201d}\u{bb}'";

/// One token: a maximal run of characters other than whitespace, "," and the Arabic comma, in code points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tok {
    pub start: usize,
    pub end: usize,
}

impl Tok {
    /// The token's text.
    pub(super) fn s<'t>(&self, t: &'t Text) -> &'t str {
        t.sub(self.start, self.end)
    }
}

fn is_separator(c: char) -> bool {
    is_space(c) || c == ',' || c == '\u{60c}'
}

/// The tokens of `t[from..to]` (a token is cut at `to`).
pub(super) fn tokens(t: &Text, from: usize, to: usize) -> Tokens<'_> {
    Tokens { ch: t.chars(), pos: from, end: to.min(t.len()) }
}

/// Every token of `t`.
pub(super) fn all_tokens(t: &Text) -> Vec<Tok> {
    tokens(t, 0, t.len()).collect()
}

/// Iterator over the tokens of a span ([`tokens`]).
#[derive(Debug)]
pub(super) struct Tokens<'t> {
    ch: &'t [char],
    pos: usize,
    end: usize,
}

impl Iterator for Tokens<'_> {
    type Item = Tok;

    fn next(&mut self) -> Option<Tok> {
        while self.pos < self.end && is_separator(self.ch[self.pos]) {
            self.pos += 1;
        }
        if self.pos >= self.end {
            return None;
        }
        let start = self.pos;
        while self.pos < self.end && !is_separator(self.ch[self.pos]) {
            self.pos += 1;
        }
        Some(Tok { start, end: self.pos })
    }
}

/// What may stand between two tokens of one address: spaces, at most one comma and at most one line break.
pub(super) fn sep_ok(sep: &str) -> bool {
    let commas = sep.chars().filter(|&c| c == ',' || c == '\u{60c}').count();
    let breaks = sep.chars().filter(|&c| c == '\n').count();
    commas <= 1 && breaks <= 1 && sep.chars().all(|c| matches!(c, ' ' | ',' | '\u{60c}' | '\n' | '\t'))
}

/// A street run consumed from an anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    /// Where the run ends (rightwards) or starts (leftwards).
    pub edge: usize,
    /// Tokens consumed, trailing particles, dashes and markers not counted.
    pub tokens: usize,
    /// Number tokens among them.
    pub nums: usize,
}

/// The text before `pos` ends with a comma, spaces and line breaks aside.
fn comma_before(t: &Text, pos: usize) -> bool {
    let ch = t.chars();
    let mut i = pos;
    while i > 0 && matches!(ch[i - 1], ' ' | '\t' | '\n') {
        i -= 1;
    }
    i > 0 && ch[i - 1] == ','
}

/// The core of a token (its closing punctuation removed) and that punctuation, quotes handled for a quoted name
/// ("ул. „Цар Освободител“ 4").
fn split_quoted<'a>(raw: &'a str, quoted: &mut bool) -> (&'a str, &'a str) {
    let opens = raw.chars().next().is_some_and(|c| OPEN_Q.contains(c));
    *quoted = *quoted || opens;
    let q = if opens { trim_start_chars(raw, OPEN_Q) } else { raw };
    let core = q.trim_end_matches(|c| TRAIL.contains(c) || OPEN_Q.contains(c));
    let rest = &q[core.len()..];
    match rest.chars().next() {
        Some(c) if CLOSE_Q.contains(c) => {
            *quoted = false;
            (core, &rest[c.len_utf8()..])
        }
        _ => (core, rest),
    }
}

/// A period after a number token is kept when a house-number piece follows ("Rózsa tér 29. 4. em.", "2381. Sk.")
/// or the number is not plain digits; before a capitalised word it ends the sentence.
fn number_period(t: &Text, tok: Tok, core: &str, next: Option<Tok>) -> bool {
    let nxt = next.map_or("", |p| trim_end_chars(p.s(t), TRAIL));
    if let Some(p) = next {
        let gap = t.sub(tok.end, p.start);
        if (gap == " " || gap.is_empty())
            && (is_num_token(nxt)
                || UNIT_WORDS.contains(&fold(nxt))
                || SUFFIX.contains(&fold(nxt))
                || ROMAN_FLOOR.is_full_match(nxt))
        {
            return true;
        }
    }
    let sentence_end = next.is_some_and(|p| {
        first_is(nxt, is_upper)
            && nxt.chars().count() >= 3
            && !super::lexicon::ABBREV.contains(&fold(nxt))
            && !t.sub(tok.end, p.start).contains(',')
    });
    !all_digits(core.chars()) && !sentence_end
}

/// Consume address-like tokens from `start` (at most `limit`): a street line and what follows it on the same
/// address (house number, unit, postcode, city; one line break before a postcode or after a comma).
pub(super) fn extend_right(t: &Text, start: usize, limit: usize) -> Run {
    let mut scan = RightScan {
        t,
        end: start,
        count: 0,
        nums: 0,
        prev_end: start,
        trailing: 0,
        caseless: 0,
        prev_kind: None,
        quoted: false,
    };
    let mut toks = tokens(t, start, t.len());
    let mut pending: Option<Tok> = None;
    while let Some(m) = pending.take().or_else(|| toks.next()) {
        let Some((kind, tok_end, stop)) = scan.step(m, &mut toks, &mut pending) else { break };
        scan.accept(m, kind, tok_end);
        if stop || scan.count >= limit {
            break;
        }
    }
    Run { edge: scan.end, tokens: scan.count - scan.trailing, nums: scan.nums }
}

/// The state of [`extend_right`].
struct RightScan<'t> {
    t: &'t Text,
    /// The end of the last token that counts (particles, dashes and markers at the end do not).
    end: usize,
    count: usize,
    nums: usize,
    prev_end: usize,
    /// Tokens at the end that do not count.
    trailing: usize,
    /// Caseless words since the last number or comma.
    caseless: usize,
    prev_kind: Option<Kind>,
    /// Inside a quoted name.
    quoted: bool,
}

impl<'t> RightScan<'t> {
    /// The kind of token `m`, its end with the punctuation it keeps, and whether the run ends after it; `None`
    /// when the run ends before it. May read the next token ahead into `pending`.
    fn step(&mut self, m: Tok, toks: &mut Tokens<'_>, pending: &mut Option<Tok>) -> Option<(Kind, usize, bool)> {
        let sep = self.t.sub(self.prev_end, m.start);
        if self.count > 0 && !sep_ok(sep) {
            return None;
        }
        let (core, mut trail) = self.split(m);
        let kind = self.kind_of(m, sep, core, &mut trail)?;
        if kind == Kind::Num && self.count > 0 && DATE.is_full_match(core) {
            return None;
        }
        let (tok_end, stop) = self.token_end(m, core, trail, kind, toks, pending)?;
        Some((kind, tok_end, stop))
    }

    /// The token without and with its trailing punctuation, or the parts of a quoted name.
    fn split(&mut self, m: Tok) -> (&'t str, &'t str) {
        let raw = m.s(self.t);
        if self.count > 0 && (raw.chars().next().is_some_and(|c| OPEN_Q.contains(c)) || self.quoted) {
            return split_quoted(raw, &mut self.quoted);
        }
        let core = trim_end_chars(raw, TRAIL);
        (core, &raw[core.len()..])
    }

    /// The kind of the token; `None` when it cannot continue the address.
    fn kind_of(&mut self, m: Tok, sep: &str, core: &str, trail: &mut &str) -> Option<Kind> {
        let mut kind = if core.is_empty() { None } else { classify(core) };
        if self.count == 0 {
            kind = Some(if is_num_token(core) { Kind::Num } else { Kind::Word });
            if *trail == "'" {
                *trail = ""; // Hebrew "רח'"
            }
        }
        if kind == Some(Kind::Lower) && self.prev_kind != Some(Kind::Particle) && self.count != 1 {
            kind = None; // "Eje vial ...", "Avenida calle 26"
        }
        if self.count > 0
            && sep.contains('\n')
            && !matches!(kind, Some(Kind::Num | Kind::Unit))
            && !comma_before(self.t, m.start)
        {
            return None; // a new line continues the address only with a postcode ("Calle Mayor 12\n28013 Madrid")
        }
        if kind == Some(Kind::Caseless) {
            // no capitals to tell a name from prose: at most 4 words between numbers / commas
            if sep.contains(',') || sep.contains('\u{60c}') {
                self.caseless = 0;
            }
            self.caseless += 1;
            if self.caseless > 4 {
                return None;
            }
            kind = Some(Kind::Word);
        } else if kind == Some(Kind::Num) {
            self.caseless = 0;
        }
        kind
    }

    /// The end of the token with the punctuation it keeps, and whether the run ends after it; `None` when the
    /// punctuation opens the next field.
    fn token_end(
        &self,
        m: Tok,
        core: &str,
        trail: &str,
        kind: Kind,
        toks: &mut Tokens<'_>,
        pending: &mut Option<Tok>,
    ) -> Option<(usize, bool)> {
        let mut tok_end = m.start + core.chars().count();
        let Some(first) = trail.chars().next() else { return Some((tok_end, false)) };
        let abbreviation = || {
            super::lexicon::ABBREV.contains(&fold(core))
                || initials(core)
                || matches!(glued_abbr(core), Some("str" | "gt"))
                || self.count == 0 && glued_abbr(core).is_some()
        };
        if trail == "." && abbreviation() {
            tok_end += 1;
        } else if trail == "." && kind == Kind::Num {
            *pending = toks.next();
            if !number_period(self.t, m, core, *pending) {
                return Some((tok_end, true));
            }
            tok_end += 1;
        } else if trail == ":" && UNIT_WORDS.contains(&fold(core)) {
            tok_end += 1; // "No: 47", "Daire: 14"
        } else if matches!(first, '!' | '?' | ':') {
            return None; // "Telefon:" opens the next field
        } else {
            return Some((tok_end, true));
        }
        Some((tok_end, false))
    }

    fn accept(&mut self, m: Tok, kind: Kind, tok_end: usize) {
        self.count += 1;
        self.nums += usize::from(kind == Kind::Num);
        self.prev_end = m.end;
        self.prev_kind = Some(kind);
        if matches!(kind, Kind::Particle | Kind::Dash | Kind::Marker) {
            self.trailing += 1;
        } else {
            self.trailing = 0;
            self.end = tok_end;
        }
    }
}

/// Consume address-like tokens that end at `pos`, leftwards (at most `limit`, within 120 characters): the street
/// line before a postcode or a state.
pub(super) fn extend_left(t: &Text, pos: usize, limit: usize) -> Run {
    let lo = pos.saturating_sub(120);
    let toks: Vec<Tok> = tokens(t, lo, pos).collect();
    let (mut start, mut n, mut nums, mut nxt) = (pos, 0, 0, pos);
    for m in toks.iter().rev() {
        if !sep_ok(t.sub(m.end, nxt)) || m.start == lo && lo > 0 {
            break;
        }
        let raw = m.s(t);
        let core = trim_end_chars(raw, TRAIL);
        let trail = &raw[core.len()..];
        let kind = match if core.is_empty() { None } else { classify(core) } {
            Some(Kind::Caseless) => Kind::Word,
            Some(Kind::Lower) | None => break,
            Some(k) => k,
        };
        if !trail.is_empty() && !(trail == "." && (abbrev(core) || kind == Kind::Num)) {
            break;
        }
        // an ID-length number that is the value of a "Label: 1234567-8" line above the street is another field
        if kind == Kind::Num
            && core.chars().filter(|&c| is_digit(c)).count() >= 6
            && t.sub(m.end, nxt).contains('\n')
            && LABEL_END.find(t, lo.max(m.start.saturating_sub(40)), m.start).is_some()
        {
            break;
        }
        n += 1;
        nums += usize::from(kind == Kind::Num);
        nxt = m.start;
        if !matches!(kind, Kind::Particle | Kind::Dash) {
            start = m.start;
        }
        if n >= limit {
            break;
        }
    }
    Run { edge: start, tokens: n, nums }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right(s: &str) -> (String, usize, usize) {
        let t = Text::new(s);
        let r = extend_right(&t, 0, 30);
        (t.sub(0, r.edge).to_owned(), r.tokens, r.nums)
    }

    #[test]
    fn tokens_split_on_whitespace_and_commas() {
        let t = Text::new("Calle Mayor 12,  3\u{ba} B\u{60c}x");
        let got: Vec<&str> = all_tokens(&t).iter().map(|k| k.s(&t)).collect();
        assert_eq!(got, ["Calle", "Mayor", "12", "3\u{ba}", "B", "x"]);
        let cut: Vec<&str> = tokens(&t, 2, 8).map(|k| k.s(&t)).collect();
        assert_eq!(cut, ["lle", "Ma"], "cut at both ends");
    }

    #[test]
    fn separators_allow_one_comma_and_one_line_break() {
        assert!(sep_ok(" "));
        assert!(sep_ok(", "));
        assert!(sep_ok(",\n"));
        assert!(!sep_ok(", ,"));
        assert!(!sep_ok("\n\n"));
        assert!(!sep_ok(" - "));
    }

    #[test]
    fn a_street_run_takes_number_unit_and_city() {
        assert_eq!(
            right("Calle Mayor 12, 3\u{ba} B, Madrid. Gracias"),
            ("Calle Mayor 12, 3\u{ba} B, Madrid".into(), 6, 2)
        );
        assert_eq!(right("Calle Mayor 12\n28013 Madrid"), ("Calle Mayor 12\n28013 Madrid".into(), 5, 2));
        assert_eq!(right("Calle Mayor 12\nGracias"), ("Calle Mayor 12".into(), 3, 1), "a new line needs a postcode");
        assert_eq!(right("Calle Mayor 12 Telefon: 5"), ("Calle Mayor 12".into(), 3, 1), "a field label ends it");
    }

    #[test]
    fn a_number_period_before_a_capitalised_word_ends_the_sentence() {
        assert_eq!(right("Rua Augusta 200. Atualizei"), ("Rua Augusta 200".into(), 3, 1));
        assert_eq!(right("Kossuth utca 29. 4. em."), ("Kossuth utca 29. 4. em.".into(), 5, 2));
    }

    #[test]
    fn a_quoted_name_is_one_piece() {
        let (s, n, nums) = right("\u{443}\u{43b}. \u{201e}\u{426}\u{430}\u{440}\u{201c} 4");
        assert_eq!((s.chars().count(), n, nums), (11, 3, 1));
    }

    #[test]
    fn a_run_to_the_left_stops_at_prose() {
        let t = Text::new("we live at Elm Street 4, Leeds LS6");
        let pos = t.as_str().find("LS6").unwrap();
        let r = extend_left(&t, pos, 14);
        assert_eq!(t.sub(r.edge, pos), "Elm Street 4, Leeds ");
        assert_eq!((r.tokens, r.nums), (4, 1));
    }
}
