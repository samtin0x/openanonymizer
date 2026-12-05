//! Addresses in scripts without word spaces: Chinese and Japanese (locality markers and a block or house
//! number), Korean (road name and building number, or an administrative area) and Thai (soi / road and a
//! postcode or Bangkok).
use super::lexicon::{CJK_LOCAL, CJK_MARK, CJK_REGION, CJK_STOP, TH_ADMIN};
use super::signals::count_after;
use crate::matching::Rx;
use crate::rule;
use crate::text::chars::is_space;
use crate::text::Text;
use std::sync::LazyLock;

static CJK_CORE: LazyLock<Rx> = rule!("address.cjk_core");
static CJK_RUN: LazyLock<Rx> = rule!("address.cjk_run");
static CJK_UNIT_END: LazyLock<Rx> = rule!("address.cjk_unit_end");
static KO: LazyLock<Rx> = rule!("address.ko");
static KO_ADMIN: LazyLock<Rx> = rule!("address.ko_admin");
static KO_UNIT: LazyLock<Rx> = rule!("address.ko_unit");
static TH: LazyLock<Rx> = rule!("address.th");
static TH_SOI: LazyLock<Rx> = rule!("address.th_soi");

/// A CJK block or house number in `t` ([`CJK_CORE`]): every match has a digit or one of 号 號 丁 番.
pub(super) fn has_cjk_number(t: &Text) -> bool {
    let marker =
        |c: char| crate::matching::is_regex_digit(c) || matches!(c, '\u{53f7}' | '\u{865f}' | '\u{4e01}' | '\u{756a}');
    t.chars().iter().any(|&c| marker(c)) && CJK_CORE.is_match(t)
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{3005}' | '\u{3007}' | '\u{30f6}' | '\u{30b1}')
}

/// The address spans of the scripts present in `t`.
pub(super) fn script_addresses(t: &Text) -> Vec<(usize, usize)> {
    let ch = t.chars();
    let mut spans = vec![];
    if ch.iter().any(|&c| is_han(c)) {
        spans.extend(cjk(t));
    }
    if ch.iter().any(|&c| ('\u{ac00}'..='\u{d7a3}').contains(&c)) {
        for m in KO.find_all(t, 0, t.len()) {
            if KO_ADMIN.find(t, m.start, m.end).is_some() || KO_UNIT.find(t, m.start, m.end).is_some() {
                spans.push((m.start, m.end));
            }
        }
    }
    if ch.iter().any(|&c| ('\u{e00}'..='\u{e7f}').contains(&c)) {
        for m in TH.find_all(t, 0, t.len()) {
            if count_after(t, m.end) {
                continue; // "ระยะทาง 42195 เมตร": a distance, not a postcode
            }
            let s = m.as_str(t);
            if TH_ADMIN.iter().filter(|k| s.contains(k.as_str())).count() >= 2 {
                spans.push((m.start, m.end));
            }
        }
        spans.extend(TH_SOI.find_all(t, 0, t.len()).into_iter().map(|m| (m.start, m.end)));
    }
    spans
}

/// Chinese / Japanese addresses: in a run of CJK text with an address marker, a block or house number
/// ("88号", "1丁目2番地", "1-2-3") after a locality marker, from the first region marker (with up to 3 characters
/// of its name) to the number and a following floor, room or building unit.
fn cjk(t: &Text) -> Vec<(usize, usize)> {
    let mut spans = vec![];
    for run in CJK_RUN.find_all(t, 0, t.len()) {
        if !t.slice(run.start, run.end).iter().any(|&c| CJK_MARK.has(c)) {
            continue;
        }
        let s = Text::new(run.as_str(t));
        let sc = s.chars();
        for core in CJK_CORE.find_all(&s, 0, s.len()) {
            // a locality before the number; a bare 号 / 番 / 段 / 室 is a train, seat, lot or paragraph number
            let left = &sc[core.start.saturating_sub(25)..core.start];
            if !left.iter().any(|&c| CJK_LOCAL.has(c)) {
                continue;
            }
            let lo = core.start.saturating_sub(25);
            let seg = &sc[lo..core.start];
            let a = lo + place_start(seg);
            let mut b = core.end;
            let tail = Text::new(s.sub(b, b + 30));
            let mut last = None;
            for u in CJK_UNIT_END.find_all(&tail, 0, tail.len()) {
                if tail.slice(0, u.start).iter().any(|&c| c != ' ' && CJK_STOP.has(c)) {
                    break;
                }
                last = Some(u.end);
            }
            if let Some(e) = last {
                b += e;
            }
            spans.push((run.start + a, run.start + b));
        }
    }
    spans
}

/// Where the place name before a number starts in `seg`: at the first region marker, keeping up to 3 characters
/// of its name, or after the last stop character.
fn place_start(seg: &[char]) -> usize {
    if let Some(first) = seg.iter().position(|&c| CJK_REGION.has(c)) {
        let mut k = first;
        while k > 0 && first - k < 3 && !CJK_STOP.has(seg[k - 1]) && !is_space(seg[k - 1]) {
            k -= 1;
        }
        return k;
    }
    seg.iter().rposition(|&c| CJK_STOP.has(c) || is_space(c)).map_or(0, |k| k + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str) -> Vec<String> {
        let t = Text::new(s);
        script_addresses(&t).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
    }

    #[test]
    fn chinese_and_japanese_addresses() {
        assert_eq!(found("\u{5bc4}\u{5230}\u{4e0a}\u{6d77}\u{5e02}\u{5f90}\u{6c47}\u{533a}\u{6f15}\u{6eaa}\u{8def}88\u{53f7}5\u{697c}\u{3002}"), ["\u{4e0a}\u{6d77}\u{5e02}\u{5f90}\u{6c47}\u{533a}\u{6f15}\u{6eaa}\u{8def}88\u{53f7}5\u{697c}"]);
        assert!(found("3\u{53f7}\u{8f66}5\u{756a}").is_empty(), "a train car and a seat");
    }

    #[test]
    fn korean_and_thai_addresses() {
        assert_eq!(
            found("\u{c11c}\u{c6b8}\u{d2b9}\u{bcc4}\u{c2dc} \u{c911}\u{ad6c} \u{c138}\u{c885}\u{b300}\u{b85c} 110"),
            ["\u{c11c}\u{c6b8}\u{d2b9}\u{bcc4}\u{c2dc} \u{c911}\u{ad6c} \u{c138}\u{c885}\u{b300}\u{b85c} 110"]
        );
        assert_eq!(
            found("\u{e0b}\u{e2d}\u{e22}\u{e2a}\u{e38}\u{e02}\u{e38}\u{e21}\u{e27}\u{e34}\u{e17} 11"),
            ["\u{e0b}\u{e2d}\u{e22}\u{e2a}\u{e38}\u{e02}\u{e38}\u{e21}\u{e27}\u{e34}\u{e17} 11"]
        );
    }
}
