//! The written shape of a national-format candidate: the phone notation it uses, if any, and the shapes of
//! identifiers, dates and ranges that look like phone numbers.

use crate::detectors::identity::{LazyRx, DATE};
use crate::text::chars::{self, is_digit};
use crate::text::Text;
use crate::{rule, rx};
use openanonymizer_stdnum::custom as validators;

static NANP: LazyRx = rule!("phone.nanp");
static BR_MOBILE: LazyRx = rule!("phone.br_mobile");
static RU_TRUNK: LazyRx = rule!("phone.ru_trunk");
static PAIRS8: LazyRx = rule!("phone.pairs8");
static ES9: LazyRx = rule!("phone.es9");
static CN_MOBILE: LazyRx = rule!("phone.cn_mobile");
static SSN: LazyRx = rule!("phone.ssn");
static YEAR_HEAD: LazyRx = rule!("phone.year_head");
static NUM_RANGE: LazyRx = rx!(r"(\d{3,6}) ?[\-–] ?(\d{3,6})");

/// A national phone notation that can stand on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layout {
    /// a trunk prefix '0': "010-4728-3159", "(09) 318 6624"
    Trunk,
    /// NANP "NNN-NNN-NNNN", "(NNN) NNN-NNNN", "1-8NN-NNN-NNNN"
    Nanp,
    /// Brazilian mobile "NN 9NNNN-NNNN"
    Br,
    /// a parenthesised area code: "(21) 97342-6158"
    Paren,
    /// Russian trunk 8: "8 (495) ...", "8-800-..."
    Ru,
    /// Danish / Norwegian "NN NN NN NN"
    Pairs8,
    /// Spanish / Portuguese "NNN NNN NNN", "NN NNN NN NN"
    Es9,
    /// an unseparated Chinese mobile "1[3-9]NNNNNNNNN"
    Cn,
}

impl Layout {
    /// The plans a layout belongs to, when it is one country's.
    pub(super) fn regions(self) -> Option<&'static [&'static str]> {
        match self {
            Layout::Br => Some(&["BR"]),
            Layout::Ru => Some(&["RU"]),
            Layout::Pairs8 => Some(&["DK", "NO"]),
            Layout::Es9 => Some(&["ES", "PT"]),
            Layout::Cn => Some(&["CN"]),
            Layout::Trunk | Layout::Nanp | Layout::Paren => None,
        }
    }
}

/// Which national phone notation `raw` (digit `groups`) is written in.
pub(super) fn layout(raw: &str, groups: &[&str]) -> Option<Layout> {
    let first = raw.chars().next()?;
    let n_groups = groups.len();
    let last_len = groups.last().map_or(0, |g| g.chars().count());
    if first == '0' || raw.starts_with("(0") {
        return Some(Layout::Trunk);
    }
    if NANP.is_full_match(raw) {
        return Some(Layout::Nanp);
    }
    if BR_MOBILE.is_full_match(raw) {
        return Some(Layout::Br);
    }
    if first == '(' && (n_groups >= 3 || last_len >= 4) {
        return Some(Layout::Paren);
    }
    if RU_TRUNK.is_match_at_start(raw) && groups.iter().map(|g| g.chars().count()).sum::<usize>() == 11 {
        return Some(Layout::Ru);
    }
    if PAIRS8.is_full_match(raw) {
        return Some(Layout::Pairs8);
    }
    if ES9.is_full_match(raw) && (raw.contains(' ') || raw.contains('.')) {
        return Some(Layout::Es9);
    }
    if n_groups == 1 && CN_MOBILE.is_full_match(raw) {
        return Some(Layout::Cn);
    }
    None
}

/// The decimal value of `s`, or -1 when it is not a decimal number.
fn decimal_or_minus_one(s: &str) -> i64 {
    chars::parse_decimal(s).unwrap_or(-1)
}

/// Two digits of day and month in either order, as in a birth date group.
fn date6(g: &str) -> bool {
    let c: Vec<char> = g.chars().collect();
    let part = |a: usize, b: usize| decimal_or_minus_one(&c[a..b.min(c.len())].iter().collect::<String>());
    let (a, b, c) = (part(0, 2), part(2, 4), part(4, c.len()));
    (1..=31).contains(&a) && (1..=12).contains(&b) || (1..=12).contains(&b) && (1..=31).contains(&c)
}

/// Layouts of identifiers, cards and references rather than phones: a birth date group (910722-4815, 1 910722
/// 3306), 4-4-4 (card / insurance numbers), SSN 3-2-4, Canadian SIN 3-3-3 with a Luhn check digit (never issued
/// with a leading 0, unlike a trunk-prefixed "063/482-731"), Korean BRN 3-2-5, number-year (70214-2022), a leading
/// year (2023-417760, 2022/30815).
pub(super) fn id_shape(raw: &str, groups: &[&str]) -> bool {
    let lens: Vec<usize> = groups.iter().map(|g| g.chars().count()).collect();
    if groups.iter().zip(&lens).any(|(g, &n)| n == 6 && date6(g)) || lens == [4, 4, 4] || SSN.is_full_match(raw) {
        return true;
    }
    if lens == [3, 3, 3] && raw.contains('-') && !raw.starts_with('0') && validators::luhn(&groups.concat())
        || lens == [3, 2, 5]
    {
        return true;
    }
    if lens.len() == 2 && lens[0] >= 4 && YEAR_HEAD.is_full_match(&format!("{} ", groups[1])) {
        return true;
    }
    YEAR_HEAD.is_match_at_start(raw)
}

/// A date at the start of the run ("12.03.2024 1430"); not when the same separator carries on with more digit
/// groups: dates have three parts, and French / Belgian numbers are written in dotted pairs ("06.12.34.56.78").
pub(super) fn date_head(raw: &str) -> bool {
    let t = Text::new(raw);
    let Some(m) = DATE.find_anchored(&t, 0, t.len()) else { return false };
    let Some(sep) = t.chars().iter().copied().find(|&c| !is_digit(c)) else { return false };
    let e = m.end;
    !(e < t.len() && t.ch(e) == sep && t.chars().get(e + 1).is_some_and(|&c| is_digit(c)))
}

/// A range of two numbers of the same length and leading digits ("4500-4599", "1200 - 1299").
pub(super) fn num_range(raw: &str) -> bool {
    let t = Text::new(raw);
    let Some(found) = NUM_RANGE.find_exact(&t, 0, t.len()) else { return false };
    let g = |k: usize| found.group(k).map(|(a, b)| t.sub(a, b)).unwrap_or_default();
    let (x, y) = (g(1), g(2));
    x.chars().count() == y.chars().count()
        && x.chars().take(2).eq(y.chars().take(2))
        && decimal_or_minus_one(y) > decimal_or_minus_one(x)
}

/// Eight digits that read as a calendar date: DDMMYYYY or YYYYMMDD with a year 1900-2099.
pub(super) fn date8(raw: &str) -> bool {
    let c: Vec<char> = raw.chars().collect();
    if c.len() != 8 || !chars::all_digits(&c) {
        return false;
    }
    let part = |a: usize, b: usize| decimal_or_minus_one(&c[a..b].iter().collect::<String>());
    let (d, mo, y) = (part(0, 2), part(2, 4), part(4, 8));
    if (1..=31).contains(&d) && (1..=12).contains(&mo) && (1900..=2099).contains(&y) {
        return true;
    }
    let (y, mo, d) = (part(0, 4), part(4, 6), part(6, 8));
    (1900..=2099).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(raw: &str) -> Vec<&str> {
        raw.split(|c: char| !c.is_ascii_digit()).filter(|g| !g.is_empty()).collect()
    }

    fn lay(raw: &str) -> Option<Layout> {
        layout(raw, &groups(raw))
    }

    #[test]
    fn layouts() {
        assert_eq!(lay("010-4728-3159"), Some(Layout::Trunk));
        assert_eq!(lay("(09) 318 6624"), Some(Layout::Trunk));
        assert_eq!(lay("212-555-0187"), Some(Layout::Nanp));
        assert_eq!(lay("(212) 555-0187"), Some(Layout::Nanp));
        assert_eq!(lay("21 97342-6158"), Some(Layout::Br));
        assert_eq!(lay("(21) 3734 6158"), Some(Layout::Paren));
        assert_eq!(lay("8 (495) 123-45-67"), Some(Layout::Ru));
        assert_eq!(lay("41 23 45 67"), Some(Layout::Pairs8));
        assert_eq!(lay("41 23.45 67"), None, "one separator throughout");
        assert_eq!(lay("612 345 678"), Some(Layout::Es9));
        assert_eq!(lay("612345678"), None, "Spanish layout needs a separator");
        assert_eq!(lay("13912345678"), Some(Layout::Cn));
        assert_eq!(lay("4512 3456"), None);
        assert_eq!(Layout::Pairs8.regions(), Some(&["DK", "NO"][..]));
        assert_eq!(Layout::Trunk.regions(), None);
    }

    #[test]
    fn identifier_shapes() {
        assert!(id_shape("910722-4815", &groups("910722-4815")), "a birth date group");
        assert!(id_shape("4512 3456 7890", &groups("4512 3456 7890")));
        assert!(id_shape("123-45-6789", &groups("123-45-6789")), "SSN");
        assert!(!id_shape("046-454-286", &groups("046-454-286")), "a leading 0 is a trunk prefix");
        assert!(id_shape("130-692-544", &groups("130-692-544")), "SIN with a Luhn check digit");
        assert!(!id_shape("130-692-545", &groups("130-692-545")));
        assert!(id_shape("214-86-31570", &groups("214-86-31570")), "Korean BRN");
        assert!(id_shape("70214-2022", &groups("70214-2022")), "number-year");
        assert!(id_shape("2023-417760", &groups("2023-417760")), "a leading year");
        assert!(!id_shape("0612 345 678", &groups("0612 345 678")));
    }

    #[test]
    fn dates_and_ranges() {
        assert!(date_head("12.03.2024 1430"));
        assert!(!date_head("06.12.34.56.78"), "dotted pairs carry on");
        assert!(!date_head("0612345678"));
        assert!(num_range("4500-4599"));
        assert!(num_range("1200 - 1299"));
        assert!(!num_range("4599-4500"), "descending");
        assert!(!num_range("4500-5599"), "different leading digits");
        assert!(date8("31122024") && date8("20241231"));
        assert!(!date8("41234567") && !date8("3112202"));
    }
}
