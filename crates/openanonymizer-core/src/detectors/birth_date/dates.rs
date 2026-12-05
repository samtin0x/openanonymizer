//! Date candidates: every real calendar date in the text that could be a date of birth.
//!
//! Numeric dates (d.m.y, y-m-d, m/d/y with `.`, `/`, `-`, full-width or spaced separators, two-digit years), a day,
//! a month name and a year in each supported language (and the Hungarian, Latvian and Lithuanian year-first
//! orders), and CJK / Korean dates with Japanese era years. A candidate must be a valid date, not in the future and
//! from 1880 on; Thai Buddhist-era years (2400-2700) are converted first.
use crate::matching::{Rx, RxMatch};
use crate::rule;
use crate::rules;
use crate::text::chars::{is_space, parse_decimal};
use crate::text::Text;
use openanonymizer_stdnum::Date;
use std::collections::HashMap;
use std::sync::LazyLock;

type LazyRx = LazyLock<Rx>;

static HAS_NUMERIC: LazyRx = rule!("birth_date.has_numeric");
static NUMERIC: LazyRx = rule!("birth_date.numeric");
static NUMERIC_DOT: LazyRx = rule!("birth_date.numeric_dot");
static YEAR_SUFFIX: LazyRx = rule!("birth_date.year_suffix");
static YEARISH: LazyRx = rule!("birth_date.yearish");
static DMY: LazyRx = rule!("birth_date.dmy");
static MDY: LazyRx = rule!("birth_date.mdy");
static YMD_HU: LazyRx = rule!("birth_date.ymd_hu");
static YDM_LV: LazyRx = rule!("birth_date.ydm_lv");
static HU_DAY_SUFFIX: LazyRx = rule!("birth_date.hu_day_suffix");
static CJK: LazyRx = rule!("birth_date.cjk");
static MONTHS: LazyLock<Vec<Rx>> =
    LazyLock::new(|| (1..=12).map(|n| rules::compile(&format!("birth_date.month_{n}"))).collect());
static ERA: LazyLock<HashMap<String, i64>> = LazyLock::new(|| rules::words("birth_date.era"));

/// The earliest plausible birth year.
const MIN_YEAR: i64 = 1880;
/// How far around a four-digit year a month-name date is searched.
const YEAR_WINDOW: usize = 45;

/// A date candidate: its span and the date it reads as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DateSpan {
    pub start: usize,
    pub end: usize,
    pub date: Date,
}

impl DateSpan {
    fn len(&self) -> usize {
        self.end - self.start
    }
}

/// Merge `spans` widened by `before` / `after` (clamped to `0..n`) into sorted, non-overlapping windows. The
/// spans must be sorted by start.
pub(super) fn windows(spans: &[(usize, usize)], n: usize, before: usize, after: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for &(a, b) in spans {
        let (a, b) = (a.saturating_sub(before), n.min(b + after));
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// `y-m-d` when it is a real date between 1880 and `today`.
fn valid(y: i64, m: i64, d: i64, today: Date) -> Option<Date> {
    if !(MIN_YEAR..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    let date = (i32::try_from(y).ok()?, u32::try_from(m).ok()?, u32::try_from(d).ok()?);
    (date <= today).then_some(date)
}

/// A four-digit year; a Thai Buddhist-era year (2400-2700) is converted.
fn year4(y: i64) -> i64 {
    if (2400..=2700).contains(&y) {
        y - 543
    } else {
        y
    }
}

/// A two-digit year in the most recent century that does not put it in the future.
fn year2(y: i64, today: Date) -> i64 {
    if 2000 + y <= i64::from(today.0) {
        2000 + y
    } else {
        1900 + y
    }
}

/// `s` without its leading and trailing whitespace (every character `is_space` accepts).
fn trim_chars(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// The date three numbers spell (`a`, `b`, `c` in text order, `s2` the second separator): y-m-d with a
/// four-digit first number, d.m.y and else m/d/y with a four-digit last one, and with two-digit numbers d.m.yy, then
/// yy.mm.dd, then m/d/yy.
fn numeric_date(a: &str, b: &str, c: &str, s2: &str, today: Date) -> Option<Date> {
    let (la, lc) = (a.chars().count(), c.chars().count());
    if la == 3 || lc == 3 || (lc == 1 && la != 4) {
        return None;
    }
    let (ia, ib, ic) = (parse_decimal(a)?, parse_decimal(b)?, parse_decimal(c)?);
    if la == 4 {
        return if lc <= 2 { valid(year4(ia), ib, ic, today) } else { None };
    }
    if lc == 4 {
        let y = year4(ic);
        return valid(y, ib, ia, today).or_else(|| valid(y, ia, ib, today));
    }
    if trim_chars(s2).is_empty() {
        return None; // "26/7 95": too loose with a two-digit year
    }
    valid(year2(ic, today), ib, ia, today)
        .or_else(|| valid(year2(ia, today), ib, ic, today))
        .or_else(|| valid(year2(ic, today), ia, ib, today))
}

/// The separators of a numeric date are one date's: the same twice, or the Danish / Swedish "d/m yyyy" and
/// "d/m-yyyy".
fn separators_agree(s1: &str, s2: &str) -> bool {
    let (s1, s2) = (trim_chars(s1), trim_chars(s2));
    if s2.is_empty() && s1 != "/" {
        return false;
    }
    s1 == s2 || (s1 == "/" && (s2 == "-" || s2.is_empty()))
}

/// The month number of a month name (folded, as matched).
fn month_number(word: &str) -> Option<i64> {
    let w = word.trim_end_matches('.');
    (1..=12).zip(MONTHS.iter()).find(|(_, rx)| rx.is_full_match(w) || rx.is_full_match(word)).map(|(n, _)| n)
}

fn group<'t>(t: &'t Text, m: &RxMatch, name: &str) -> &'t str {
    m.named(name).map_or("", |(a, b)| t.sub(a, b))
}

/// The end of the suffix that starts at a position, if one does.
type Suffix<'a> = &'a dyn Fn(usize) -> Option<usize>;

/// The matches of `rx` in `a..b`, each extended by what `suffix` matches right after it (a year or day suffix,
/// which never fails the date: "14.03.1982 r.", "1982. március 14-én"), as (match, end with the suffix).
fn with_suffix(
    rx: &Rx,
    suffix: &dyn Fn(usize) -> Option<usize>,
    t: &Text,
    a: usize,
    b: usize,
) -> Vec<(RxMatch, usize)> {
    let mut out = vec![];
    let mut pos = a;
    while let Some(m) = rx.find(t, pos, b) {
        let end = suffix(m.end).unwrap_or(m.end);
        pos = end;
        out.push((m, end));
    }
    out
}

/// A closing dot ("14.03.1982.") or a year suffix ("r.", "г.", "godine", "م") at `e`: its end.
fn numeric_suffix(text: &Text, e: usize) -> Option<usize> {
    let n = text.len();
    NUMERIC_DOT.find_anchored(text, e, n).or_else(|| YEAR_SUFFIX.find_anchored(text, e, n)).map(|m| m.end)
}

fn numeric_dates(text: &Text, today: Date, out: &mut Vec<DateSpan>) {
    let n = text.len();
    if HAS_NUMERIC.find(text, 0, n).is_none() {
        return;
    }
    for (m, end) in with_suffix(&NUMERIC, &|e| numeric_suffix(text, e), text, 0, n) {
        let g = |name| group(text, &m, name);
        let Some(date) = numeric_date(g("a"), g("b"), g("c"), g("s2"), today) else { continue };
        if separators_agree(g("s1"), g("s2")) {
            out.push(DateSpan { start: m.start, end, date });
        }
    }
}

/// Month-name dates, searched only around a four-digit year.
fn month_name_dates(text: &Text, folded: &Text, today: Date, out: &mut Vec<DateSpan>) {
    let years: Vec<(usize, usize)> = YEARISH.find_all(text, 0, text.len()).iter().map(|m| (m.start, m.end)).collect();
    for (a, b) in windows(&years, text.len(), YEAR_WINDOW, YEAR_WINDOW) {
        let year_suffix = |e| YEAR_SUFFIX.find_anchored(folded, e, b).map(|m| m.end);
        let day_suffix = |e| HU_DAY_SUFFIX.find_anchored(folded, e, b).map(|m| m.end);
        let none = |_| None;
        let orders: [(&Rx, Suffix<'_>); 4] =
            [(&DMY, &year_suffix), (&MDY, &none), (&YMD_HU, &day_suffix), (&YDM_LV, &none)];
        for (rx, suffix) in orders {
            for (m, end) in with_suffix(rx, suffix, folded, a, b) {
                let Some(month) = month_number(group(folded, &m, "mon")) else { continue };
                let (Some(y), Some(d)) = (parse_decimal(group(folded, &m, "y")), parse_decimal(group(folded, &m, "d")))
                else {
                    continue;
                };
                if let Some(date) = valid(year4(y), month, d, today) {
                    out.push(DateSpan { start: m.start, end, date });
                }
            }
        }
    }
}

/// 年月日 / 년 월 일 dates, with Japanese era years (元年 is year 1).
fn cjk_dates(text: &Text, today: Date, out: &mut Vec<DateSpan>) {
    let s = text.as_str();
    if !s.contains('年') && !s.contains('년') {
        return;
    }
    for m in CJK.find_all(text, 0, text.len()) {
        let g = |name| group(text, &m, name);
        let year = match ERA.get(g("era")) {
            Some(base) if g("ey") == "元" => Some(base + 1),
            Some(base) => parse_decimal(g("ey")).map(|y| base + y),
            None => parse_decimal(g("y")).map(year4),
        };
        let (Some(y), Some(mo), Some(d)) = (year, parse_decimal(g("m")), parse_decimal(g("d"))) else { continue };
        if let Some(date) = valid(y, mo, d, today) {
            out.push(DateSpan { start: m.start, end: m.end, date });
        }
    }
}

/// The date candidates of `text` (and its folded copy, same offsets), by start; of overlapping readings the
/// longest (the first of equally long ones).
pub(super) fn dates(text: &Text, folded: &Text, today: Date) -> Vec<DateSpan> {
    let mut found = vec![];
    numeric_dates(text, today, &mut found);
    month_name_dates(text, folded, today, &mut found);
    cjk_dates(text, today, &mut found);
    found.sort_by_key(|d| (d.start, std::cmp::Reverse(d.end)));
    let mut kept: Vec<DateSpan> = vec![];
    for d in found {
        match kept.last_mut() {
            Some(last) if d.start < last.end => {
                if d.len() > last.len() {
                    *last = d;
                }
            }
            _ => kept.push(d),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    const TODAY: Date = (2026, 1, 15);

    fn found(s: &str) -> Vec<(usize, usize, Date)> {
        let t = Text::new(s);
        let f = Text::new(&fold(s));
        dates(&t, &f, TODAY).into_iter().map(|d| (d.start, d.end, d.date)).collect()
    }

    fn one(s: &str) -> Option<(String, Date)> {
        let t = Text::new(s);
        let v = found(s);
        assert!(v.len() <= 1, "{s}: {v:?}");
        v.first().map(|&(a, b, d)| (t.sub(a, b).to_owned(), d))
    }

    #[test]
    fn numeric_orders_and_separators() {
        assert_eq!(one("am 14.03.1982 um"), Some(("14.03.1982".into(), (1982, 3, 14))));
        assert_eq!(one("on 1982-03-14."), Some(("1982-03-14.".into(), (1982, 3, 14))), "a closing dot is kept");
        assert_eq!(one("on 03/14/1982"), Some(("03/14/1982".into(), (1982, 3, 14))), "m/d/y when d.m.y fails");
        assert_eq!(one("le 14 / 03 / 1982"), Some(("14 / 03 / 1982".into(), (1982, 3, 14))));
        assert_eq!(one("dne 14．03．1982"), Some(("14．03．1982".into(), (1982, 3, 14))));
        assert_eq!(one("född 14/3 1982"), Some(("14/3 1982".into(), (1982, 3, 14))), "Danish / Swedish d/m yyyy");
        assert_eq!(one("født 14/3-1982"), Some(("14/3-1982".into(), (1982, 3, 14))));
        assert_eq!(one("14.3-1982"), None, "mixed separators");
        assert_eq!(one("14.3 1982"), None, "a space before the year only after d/m");
    }

    #[test]
    fn two_digit_years_and_their_readings() {
        assert_eq!(one("14.03.82"), Some(("14.03.82".into(), (1982, 3, 14))));
        assert_eq!(one("05.03.14"), Some(("05.03.14".into(), (2014, 3, 5))), "d.m.yy in this century");
        assert_eq!(one("82.03.14"), Some(("82.03.14".into(), (1982, 3, 14))), "yy.mm.dd");
        assert_eq!(one("03/31/82"), Some(("03/31/82".into(), (1982, 3, 31))), "m/d/yy");
        assert_eq!(one("26/7 95"), None, "a spaced two-digit year");
        assert_eq!(one("14.03.1"), None);
        assert_eq!(one("140.03.1982"), None);
    }

    #[test]
    fn suffixes_belong_to_the_span() {
        assert_eq!(one("ur. 14.03.1982 r. w"), Some(("14.03.1982 r.".into(), (1982, 3, 14))));
        assert_eq!(one("14.03.1982 г. в"), Some(("14.03.1982 г.".into(), (1982, 3, 14))));
        assert_eq!(one("14.03.1982. godine"), Some(("14.03.1982.".into(), (1982, 3, 14))));
        assert_eq!(one("14.03.1982 godine u"), Some(("14.03.1982 godine".into(), (1982, 3, 14))));
    }

    #[test]
    fn numbers_inside_longer_runs_are_not_dates() {
        assert_eq!(one("v2.14.03.1982"), None);
        assert_eq!(one("1.14.03.1982"), None);
        assert_eq!(one("10:14.03.1982"), None);
        assert_eq!(one("14.03.19821"), None);
        assert_eq!(one("14.03.1982.5"), None);
        assert_eq!(one("14.03.1982,7"), None);
    }

    #[test]
    fn impossible_future_and_early_dates_are_dropped() {
        assert_eq!(one("30.02.1982"), None);
        assert_eq!(one("29.02.1984"), Some(("29.02.1984".into(), (1984, 2, 29))));
        assert_eq!(one("14.03.2027"), None, "after today");
        assert_eq!(one("14.03.1879"), None, "before 1880");
        assert_eq!(one("16.01.2026"), None, "tomorrow");
        assert_eq!(one("15.01.2026"), Some(("15.01.2026".into(), (2026, 1, 15))));
    }

    #[test]
    fn month_names_in_several_languages() {
        assert_eq!(one("born 14 March 1982 in"), Some(("14 March 1982".into(), (1982, 3, 14))));
        assert_eq!(one("born March 14th, 1982 in"), Some(("March 14th, 1982".into(), (1982, 3, 14))));
        assert_eq!(one("am 14. März 1982"), Some(("14. März 1982".into(), (1982, 3, 14))));
        assert_eq!(one("el 14 de marzo de 1982"), Some(("14 de marzo de 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 d'abril de 1982"), Some(("14 d'abril de 1982".into(), (1982, 4, 14))));
        assert_eq!(one("14 kwietnia 1982 r."), Some(("14 kwietnia 1982 r.".into(), (1982, 4, 14))));
        assert_eq!(one("14 марта 1982 г."), Some(("14 марта 1982 г.".into(), (1982, 3, 14))));
        assert_eq!(one("14 Μαρτίου 1982"), Some(("14 Μαρτίου 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 maaliskuuta 1982"), Some(("14 maaliskuuta 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 Mart 1982"), Some(("14 Mart 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 במרץ 1982"), Some(("14 במרץ 1982".into(), (1982, 3, 14))), "Hebrew ב prefix");
        assert_eq!(one("14 مارس 1982"), Some(("14 مارس 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 मार्च 1982"), Some(("14 मार्च 1982".into(), (1982, 3, 14))));
        assert_eq!(one("14 Jan. 1982"), Some(("14 Jan. 1982".into(), (1982, 1, 14))));
    }

    #[test]
    fn year_first_orders() {
        assert_eq!(one("1982. március 14."), Some(("1982. március 14.".into(), (1982, 3, 14))), "Hungarian");
        assert_eq!(one("1982. márciusán 14-én"), None, "no month name with a case ending");
        assert_eq!(one("1982. gada 14. marts"), Some(("1982. gada 14. marts".into(), (1982, 3, 14))), "Latvian");
        assert_eq!(one("1982 m. kovo 14 d."), Some(("1982 m. kovo 14 d.".into(), (1982, 3, 14))), "Lithuanian");
    }

    #[test]
    fn thai_buddhist_era() {
        assert_eq!(one("14 มีนาคม พ.ศ. 2525"), Some(("14 มีนาคม พ.ศ. 2525".into(), (1982, 3, 14))));
        assert_eq!(one("14.03.2525"), Some(("14.03.2525".into(), (1982, 3, 14))));
    }

    #[test]
    fn cjk_dates_and_japanese_eras() {
        assert_eq!(one("1982年3月14日生"), Some(("1982年3月14日".into(), (1982, 3, 14))));
        assert_eq!(one("1982년 3월 14일"), Some(("1982년 3월 14일".into(), (1982, 3, 14))));
        assert_eq!(one("昭和57年3月14日"), Some(("昭和57年3月14日".into(), (1982, 3, 14))));
        assert_eq!(one("平成元年1月8日"), Some(("平成元年1月8日".into(), (1989, 1, 8))));
        assert_eq!(one("令和9年1月1日"), None, "in the future");
    }

    #[test]
    fn a_month_word_must_stand_alone() {
        assert_eq!(one("14 marchand 1982"), None);
        assert_eq!(one("14 Marzipan 1982"), None);
        assert_eq!(one("14 mar.x 1982"), None);
    }

    #[test]
    fn a_month_name_needs_a_year_nearby() {
        assert_eq!(one("14 March"), None);
        assert_eq!(one("14 March, the year of our move, which was in 1982"), None, "no year where the date ends");
    }

    #[test]
    fn overlapping_readings_keep_the_longest() {
        let v = found("14.03.1982 and 1982-03-15");
        assert_eq!(v, [(0, 10, (1982, 3, 14)), (15, 25, (1982, 3, 15))]);
        assert_eq!(found("14 March 1982 г."), [(0, 16, (1982, 3, 14))]);
    }

    #[test]
    fn windows_merge_overlaps() {
        assert_eq!(windows(&[(10, 14), (30, 34), (200, 204)], 220, 10, 10), [(0, 44), (190, 214)]);
        assert_eq!(windows(&[], 5, 1, 1), []);
    }
}
