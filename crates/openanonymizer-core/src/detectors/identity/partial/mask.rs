//! Mask runs: digits, separators and mask characters with at least two adjacent mask characters, and the layouts
//! that say on their own what a partly masked value is.

use crate::detectors::identity::LazyRx;
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars::{count_digits, is_digit, parse_decimal};
use crate::text::Text;
use std::sync::LazyLock;

pub(super) static HAS_MASK: LazyRx = rule!("partial.has_mask");
static HASHES: LazyRx = rule!("partial.hashes");
static ELLIPSIS: LazyRx = rule!("partial.ellipsis");
static X_TOKEN: LazyRx = rule!("partial.x_token");
static MASK_RUN: LazyRx = rule!("partial.mask_run");
static IP: LazyRx = rule!("partial.ip");
static WORD: LazyRx = rule!("partial.word");
static CC_ONLY: LazyRx = rule!("partial.cc_only");
static STARS: LazyRx = rule!("partial.stars");
static STATUS_CLASS: LazyRx = rule!("partial.status_class");
static POWER: LazyRx = rule!("partial.power");
static BIRTH_PREFIX: LazyRx = rule!("partial.birth_prefix");
static LOCAL_PHONE: LazyRx = rule!("partial.local_phone");
static LOOSE_TAIL: LazyRx = rule!("partial.loose_tail");

/// The characters that stand for a hidden digit besides `*` (bullets, fullwidth and heavy asterisks, blocks,
/// the ellipsis); a short list, searched in order.
static MASK_CHARS: LazyLock<Vec<char>> = LazyLock::new(|| {
    rules::words::<Vec<String>>("partial.mask_chars").iter().filter_map(|s| s.chars().next()).collect()
});

/// The layouts of partly masked values (national formats; the visible digits are not checked), as (rule, kind).
static SHAPES: LazyLock<Vec<(Rx, String)>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct Shape {
        kind: String,
        rule: crate::matching::RuleSpec,
    }
    let rows: Vec<Shape> =
        rules::file("partial").table["shape"].clone().try_into().unwrap_or_else(|e| panic!("partial.shape: {e}"));
    rows.into_iter().map(|s| (crate::observe::in_family("module rules", || Rx::from_spec(&s.rule)), s.kind)).collect()
});

/// A mask run: its span in the text and its characters with every mask character written `*`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) masked: String,
}

/// The text with every mask character written `*` (same length). `#` counts in groups of three or more that are
/// not a markdown heading, `...` before a digit counts, and `X` / `x` count only as a whole group at the edge of
/// a digit token ("XXX-XX-5186", "07X-XXX-2390"), never inside a word or a hex literal ("0x1F").
fn mask_view(text: &Text) -> Text {
    let mut w: Vec<char> =
        text.chars().iter().map(|&c| if !c.is_ascii() && MASK_CHARS.contains(&c) { '*' } else { c }).collect();
    let star = |w: &mut Vec<char>, rx: &Rx, keep: &dyn Fn(&Text, usize, usize) -> bool| {
        let t = Text::from_chars(w);
        for m in rx.find_all(&t, 0, t.len()) {
            if !keep(&t, m.start, m.end) {
                w[m.start..m.end].iter_mut().filter(|c| **c != '*').for_each(|c| *c = '*');
            }
        }
    };
    if w.contains(&'#') {
        star(&mut w, &HASHES, &heading);
    }
    if w.windows(3).any(|x| x == ['.', '.', '.']) {
        star(&mut w, &ELLIPSIS, &|_, _, _| false);
    }
    if w.iter().any(|&c| c == 'X' || c == 'x') {
        let t = Text::from_chars(&w);
        for m in X_TOKEN.find_all(&t, 0, t.len()) {
            w[m.start..m.end].iter_mut().filter(|c| matches!(**c, 'X' | 'x')).for_each(|c| *c = '*');
        }
    }
    Text::from_chars(&w)
}

/// A markdown heading ("### 2025 terms"), not a masked group ("### ### 1234").
fn heading(w: &Text, a: usize, b: usize) -> bool {
    (a == 0 || w.ch(a - 1) == '\n') && b - a <= 6 && w.sub(b, b + 1) == " " && w.sub(b + 1, b + 2) != "#"
}

/// Markdown bold around a number ("**Total 5678**"), not a mask.
fn bold(text: &Text, a: usize, b: usize) -> bool {
    let r = text.sub(a, b);
    let line_start = text.line_start(a);
    let line_end = text.line_end(b);
    if r.starts_with("**") && !r.starts_with("***") && text.sub(b, line_end).contains("**") {
        return true;
    }
    r.ends_with("**") && !r.ends_with("***") && text.sub(line_start, a).matches("**").count() % 2 == 1
}

/// The mask runs of `text` that can be partly masked values: not an IP address, a word in capitals, a lone
/// star ("Visa *4291" excepted), a country-code format ("+49 XXXX XXXXXXX"), markdown bold, an HTTP status class
/// ("4xx/5xx") or a power ("2**20").
pub(super) fn runs(text: &Text) -> Vec<Run> {
    let w = mask_view(text);
    let mut out = vec![];
    for m in MASK_RUN.find_all(&w, 0, w.len()) {
        let (mut a, b) = (m.start, m.end);
        if w.ch(a) == '(' && !w.sub(a, b).contains(')') {
            a += 1;
        }
        let run = w.sub(a, b);
        let rt = Text::new(run);
        let stars: Vec<usize> = STARS.find_all(&rt, 0, rt.len()).iter().map(|s| s.end - s.start).collect();
        if stars.is_empty()
            || count_digits(run.chars()) == 0
            || IP.find_exact(&rt, 0, rt.len()).is_some()
            || WORD.find(&rt, 0, rt.len()).is_some()
        {
            continue;
        }
        if stars.iter().max() < Some(&2) && !(run.starts_with('*') && rt.len() == 5) {
            continue;
        }
        if run.starts_with('+') && CC_ONLY.is_full_match(&run.replace('*', "")) {
            continue;
        }
        if stars.iter().sum::<usize>() + count_digits(run.chars()) < 4 || bold(text, a, b) {
            continue;
        }
        if STATUS_CLASS.find_exact(&rt, 0, rt.len()).is_some() || POWER.find_exact(text, a, b).is_some() {
            continue;
        }
        out.push(Run { start: a, end: b, masked: run.to_owned() });
    }
    out
}

/// `(a, b, c)` read as day-month or month-day.
fn date6(a: &str, b: &str, c: &str) -> bool {
    let (a, b, c) = (parse_decimal(a).unwrap_or(0), parse_decimal(b).unwrap_or(0), parse_decimal(c).unwrap_or(0));
    ((1..=31).contains(&a) && (1..=12).contains(&b)) || ((1..=12).contains(&b) && (1..=31).contains(&c))
}

/// The kind (`CARD`, `ID`, `PHONE`) of a partly masked value whose layout says what it is.
pub(super) fn shape(run: &str) -> Option<&'static str> {
    let t = Text::new(run);
    for (rx, kind) in SHAPES.iter() {
        if rx.find_exact(&t, 0, t.len()).is_some() {
            return Some(kind);
        }
    }
    let shown = run.chars().filter(|&c| is_digit(c) || c == '*').count();
    if run.starts_with('+') && shown >= 8 {
        return Some("PHONE");
    }
    if let Some(m) = BIRTH_PREFIX.find_exact(&t, 0, t.len()) {
        let g = |i| m.group(i).map_or("", |(s, e)| t.sub(s, e));
        if date6(g(1), g(2), g(3)) {
            return Some("ID");
        }
    }
    if LOCAL_PHONE.find_exact(&t, 0, t.len()).is_some() && (9..=12).contains(&shown) && count_digits(run.chars()) >= 3 {
        return Some("PHONE");
    }
    None
}

/// Digits standing apart from the mask ("**** 4", "******** (8", "***** 5/5").
pub(super) fn loose_tail(run: &str) -> bool {
    LOOSE_TAIL.is_match_str(run)
}

/// At most `n` digits in `run`.
pub(super) fn few_digits(run: &str, n: usize) -> bool {
    count_digits(run.chars()) <= n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(s: &str) -> String {
        mask_view(&Text::new(s)).as_str().to_owned()
    }

    fn found(s: &str) -> Vec<String> {
        runs(&Text::new(s)).into_iter().map(|r| r.masked).collect()
    }

    #[test]
    fn mask_characters_become_stars() {
        assert_eq!(view("•••• ●●●● ∗∗ ＊ █■ …"), "**** **** ** * ** *");
        assert_eq!(view("XXX-XX-4417"), "***-**-4417");
        assert_eq!(view("07X-XXX-2390"), "07*-***-2390");
        assert_eq!(view("0x1F Xavier"), "0x1F Xavier", "hex and words keep their x");
        assert_eq!(view("### ### 4417"), "*** *** 4417");
        assert_eq!(view("### 2031 plans"), "### 2031 plans", "a markdown heading");
        assert_eq!(view("ends ...4417"), "ends ***4417");
    }

    #[test]
    fn runs_need_a_mask_group_and_a_digit() {
        assert_eq!(found("card **** **** **** 4417"), ["**** **** **** 4417"]);
        assert_eq!(found("Visa *4417"), ["*4417"], "one star before four digits");
        assert!(found("a *4 b").is_empty());
        assert!(found("****").is_empty(), "no digit");
    }

    #[test]
    fn runs_that_are_not_masks() {
        for s in ["192.168.*.*", "+49 XXXX XXXXXXX", "**Total 5678** due", "4**/5**", "2**20", "**** ABC 12"] {
            assert!(found(s).is_empty(), "{s:?}: {:?}", found(s));
        }
    }

    #[test]
    fn shapes_name_the_kind() {
        assert_eq!(shape("****-****-****-4417"), Some("CARD"));
        assert_eq!(shape("************4417"), Some("CARD"));
        assert_eq!(shape("***-**-4417"), Some("ID"));
        assert_eq!(shape("***.***.***-17"), Some("ID"));
        assert_eq!(shape("930514-1******"), Some("ID"));
        assert_eq!(shape("138****4417"), Some("PHONE"));
        assert_eq!(shape("+44 **** 4417"), Some("PHONE"));
        assert_eq!(shape("140392-****"), Some("ID"), "a birth date prefix");
        assert_eq!(shape("409932-****"), None, "not a date");
        assert_eq!(shape("(030) **** 4417"), Some("PHONE"));
        assert_eq!(shape("**4417"), None);
    }

    #[test]
    fn loose_digits() {
        assert!(loose_tail("**** 4"));
        assert!(loose_tail("******** (8"));
        assert!(!loose_tail("****4417"));
        assert!(few_digits("**** 12", 2) && !few_digits("**** 123", 2));
    }
}
