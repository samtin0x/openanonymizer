//! IMEI / IMEISV: 14 to 16 digits after a label or next to a handset's name.
use super::DEVICE_CTX;
use crate::detectors::context::{sentence, EXAMPLE};
use crate::detectors::{LengthIndex, Match, Reason};
use crate::matching::{Lexicon, Rx};
use crate::rules;
use crate::text::chars::is_decimal;
use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

/// 14-16 digits with single separators, not glued to a longer number or a word.
static RUN: LazyLock<Rx> = crate::rule!("device.imei_run");
/// "IMEI", "IMEISV", the `*#06#` dial code, "device ID" ...
static LABEL: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.imei_label"));
/// Subscriber and SIM numbers (IMSI, ICCID, MEID, ESN, MSISDN).
static SUBSCRIBER: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.imsi_etc"));
/// IMEIs published as examples or test values.
static PUBLISHED: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("device.published_examples"));

/// How far a label may stand before the value, or after it.
const LABEL_BEFORE: usize = 260;
const LABEL_AFTER: usize = 25;
/// A label at most this far before the value binds it tightly.
const TIGHT: usize = 45;

/// A label near a value: its span and its distance before the value (0 for one after it).
#[derive(Clone, Copy)]
struct Label {
    end: usize,
    gap: usize,
}

pub(super) fn find(text: &Text, folded: &Text, strict: bool, found: &[Match]) -> Vec<Match> {
    let labels: Vec<(usize, usize)> =
        LABEL.find_all(folded, 0, folded.len()).iter().map(|hit| (hit.start, hit.end)).collect();
    let found = LengthIndex::new(found.iter().map(|hit| (hit.start, hit.end)));
    let mut out = vec![];
    for hit in RUN.find_all(text, 0, text.len()) {
        let (value_start, value_end) = (hit.start, hit.end);
        let digits: String = text.slice(value_start, value_end).iter().filter(|&&c| is_decimal(c)).collect();
        if distinct(&digits) <= 2 || PUBLISHED.contains(&digits) {
            continue; // an emulator's zeros, a filler, a published example
        }
        let mut label = nearest_label(&labels, value_start, value_end);
        let tight = label.is_some_and(|near| near.gap <= TIGHT);
        if let Some(other) = SUBSCRIBER.find(folded, value_start.saturating_sub(30), value_start) {
            if label.is_none_or(|near| other.start > near.end) {
                continue; // "IMSI 310150123456789": a subscriber number, not the handset
            }
        }
        let n = digits.chars().count();
        let kind = match n {
            15 => {
                let valid = luhn(&digits);
                if valid && label.is_none() && !strict && handset_on_line(text, folded, value_start, value_end) {
                    label = Some(Label { end: value_start, gap: 0 });
                }
                if valid && (label.is_some() || strict) {
                    "IMEI"
                } else if !valid && tight {
                    "IMEI_UNVERIFIED"
                } else {
                    continue;
                }
            }
            14 if tight => "IMEI", // the check digit is not part of the transmitted IMEI
            16 if tight && !digits.ends_with("99") => "IMEI", // IMEISV
            _ => continue,
        };
        let (s, e) = sentence(text, value_start, value_end, 140, 100, true);
        if EXAMPLE.is_match_in(folded, s, e) || found.overlaps_at_least(value_start, value_end, value_end - value_start)
        {
            continue;
        }
        let reason = if kind == "IMEI" && n == 15 { Reason::Checksum } else { Reason::Context };
        out.push(Match::new(value_start, value_end, kind, digits, reason));
    }
    out
}

/// The nearest label before `a` (within [`LABEL_BEFORE`]), else the first one right after `b`.
/// `labels` are disjoint and in order.
fn nearest_label(labels: &[(usize, usize)], a: usize, b: usize) -> Option<Label> {
    let before = labels.partition_point(|&(_, e)| e <= a);
    if let Some(&(_, e)) = before.checked_sub(1).map(|i| &labels[i]) {
        if a - e <= LABEL_BEFORE {
            return Some(Label { end: e, gap: a - e });
        }
    }
    let after = labels.partition_point(|&(s, _)| s < b);
    labels.get(after).filter(|&&(s, _)| s - b <= LABEL_AFTER).map(|&(_, e)| Label { end: e, gap: 0 })
}

/// A handset named on the value's line, from 80 characters before it to 40 after.
fn handset_on_line(text: &Text, folded: &Text, a: usize, b: usize) -> bool {
    let ch = text.chars();
    let (lo, hi) = (a.saturating_sub(80), (b + 40).min(ch.len()));
    let start = ch[lo..a].iter().rposition(|&c| c == '\n').map_or(lo, |i| lo + i + 1);
    let end = ch[b..hi].iter().position(|&c| c == '\n').map_or(hi, |i| b + i);
    DEVICE_CTX.is_match_in(folded, start, end)
}

fn distinct(s: &str) -> usize {
    s.chars().collect::<HashSet<char>>().len()
}

/// The Luhn check, each digit counted as its code point's distance from `0` (so only ASCII digits are digits).
fn luhn(digits: &str) -> bool {
    let mut sum: i64 = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let mut x = i64::from(u32::from(c)) - 48;
        if i % 2 == 1 {
            x *= 2;
            if x > 9 {
                x -= 9;
            }
        }
        sum += x;
    }
    sum % 10 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    fn run(s: &str) -> Vec<(String, &'static str)> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        find(&t, &f, false, &[]).into_iter().map(|m| (m.value, kind(&m.kind))).collect()
    }

    fn kind(k: &str) -> &'static str {
        if k == "IMEI" {
            "IMEI"
        } else {
            "IMEI_UNVERIFIED"
        }
    }

    // 49-386125-704213-4: TAC 49386125, serial 704213, Luhn check digit 4 (self-made)
    const VALID: &str = "493861257042134";

    #[test]
    fn a_labelled_valid_imei() {
        assert!(luhn(VALID) && !luhn("493861257042131"));
        assert_eq!(run(&format!("IMEI: {VALID}")), [(VALID.to_owned(), "IMEI")]);
        assert_eq!(run("IMEI 49-386125-704213-4"), [(VALID.to_owned(), "IMEI")]);
        assert_eq!(run(&format!("{VALID} (IMEI)")), [(VALID.to_owned(), "IMEI")], "a label right after");
    }

    #[test]
    fn a_valid_imei_next_to_a_handset() {
        assert_eq!(run(&format!("Leihgeräte: Pixel 7, {VALID}, ausgegeben")).len(), 1);
        assert!(run(&format!("Reference {VALID} for the order")).is_empty(), "no label, no handset");
    }

    #[test]
    fn a_luhn_failing_value_with_a_tight_label_is_unverified() {
        assert_eq!(run("IMEI: 493861257042131"), [("493861257042131".to_owned(), "IMEI_UNVERIFIED")]);
        let far = format!("IMEI{}493861257042131", " word".repeat(12));
        assert!(run(&far).is_empty(), "a loose label is not enough");
    }

    #[test]
    fn fourteen_and_sixteen_digits_need_a_tight_label() {
        assert_eq!(run("IMEI 49386125704213").len(), 1);
        assert_eq!(run("IMEISV 4938612570421305").len(), 1);
        assert!(run("IMEISV 4938612570421399").is_empty(), "software version 99 is reserved");
        assert!(run("Phone 49386125704213").is_empty());
    }

    #[test]
    fn subscriber_numbers_fillers_and_examples_stay() {
        assert!(run(&format!("IMSI {VALID}")).is_empty());
        assert!(run("IMEI: 121212121212121").is_empty(), "two digits repeated");
        assert!(run("IMEISV 3520990017614823").is_empty(), "a published example");
        assert!(run(&format!("Example IMEI: {VALID}")).is_empty());
    }

    #[test]
    fn a_longer_match_wins_over_the_imei() {
        let t = Text::new(&format!("IMEI {VALID}"));
        let f = Text::from(fold(t.as_str()));
        let longer = Match::new(0, t.len(), "SECRET", "", Reason::Structured);
        assert!(find(&t, &f, false, &[longer]).is_empty());
        let shorter = Match::new(5, 12, "PHONE", "", Reason::Pattern);
        assert_eq!(find(&t, &f, false, &[shorter]).len(), 1);
    }

    #[test]
    fn the_strict_switches_need_no_label() {
        let t = Text::new(&format!("Reference {VALID} for the order"));
        let f = Text::from(fold(t.as_str()));
        assert_eq!(find(&t, &f, true, &[]).len(), 1);
    }
}
