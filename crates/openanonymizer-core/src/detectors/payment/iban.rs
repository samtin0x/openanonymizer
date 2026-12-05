//! IBANs: the typed IBAN finder (lookalike letters and separators repaired before the check), IBANs in any letter
//! case and with any separators, and labelled IBAN-shaped values that fail the check.

use crate::cues::Cues;
use crate::detectors::identity::{strip_separators, SEP};
use crate::detectors::{Detector, Match, Reason, SpanIndex};
use crate::matching::{Rx, RxMatch};
use crate::text::chars::{self, is_alphanumeric, is_digit};
use crate::text::{slice_clamped, Text};
use crate::{rule, rules};
use openanonymizer_stdnum::{custom as validators, Scheme};
use std::collections::HashMap;
use std::sync::LazyLock;

static IBAN_LEN: LazyLock<HashMap<String, usize>> = LazyLock::new(|| rules::words("iban.iban_len"));
static RX: LazyLock<Rx> = rule!("iban.rx");
static QUICK: LazyLock<Rx> = rule!("iban.quick");
static ACCOUNT: LazyLock<Rx> = rule!("iban.account");

/// An IBAN cue or an account word near `a..b`.
fn iban_label_near(cues: &Cues, a: usize, b: usize) -> bool {
    if let Some(c) = cues.before(a, 40) {
        if &*c.kind == "IBAN" {
            return true;
        }
    }
    let f = &cues.folded;
    if ACCOUNT.find_all(f, a.saturating_sub(48), a).iter().any(|m| m.end <= a) {
        return true;
    }
    ACCOUNT.find(f, b, (b + 30).min(f.len())).is_some()
}

pub fn ibans(text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
    if QUICK.find(text, 0, text.len()).is_none() {
        return vec![];
    }
    let taken = SpanIndex::new(taken.iter().map(|t| (t.start, t.end)));
    let mut out = vec![];
    for m in RX.find_all(text, 0, text.len()) {
        let g = text.slice(m.start, m.end);
        let compact: Vec<char> = g.iter().copied().filter(|c| !" .-/".contains(*c)).collect();
        let cc: String = [g[0], compact[1]].iter().collect::<String>().to_uppercase();
        let Some(&n) = IBAN_LEN.get(&cc) else { continue };
        let mut k = 0;
        let mut end = None;
        for i in m.start..m.end {
            if is_alphanumeric(text.ch(i)) {
                k += 1;
                if k == n {
                    end = Some(i + 1);
                    break;
                }
            }
        }
        let Some(end) = end else { continue };
        if end < text.len() && is_alphanumeric(text.ch(end)) {
            continue;
        }
        let a = m.start;
        if taken.covers(a, end) {
            continue;
        }
        let val: String =
            text.slice(a, end).iter().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
        let tail: Vec<char> = val.chars().skip(4).collect();
        if !chars::all_alphanumeric(&tail) {
            continue;
        }
        if Scheme::Iban.is_valid(&val) {
            out.push(Match::new(a, end, "IBAN", text.sub(a, end), Reason::Checksum));
        } else if iban_label_near(cues, a, end) && val.chars().filter(|&c| is_digit(c)).count() >= n / 2 {
            out.push(Match::new(a, end, "IBAN_UNVERIFIED", text.sub(a, end), Reason::Context));
        }
    }
    out
}

/// IBANs in any letter case or grouping, and labelled IBAN-shaped values that fail the check ([`ibans`]).
#[derive(Debug)]
pub struct Ibans;

impl Detector for Ibans {
    fn name(&self) -> &'static str {
        "ibans"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        ibans(text, cues, taken)
    }
}

pub(crate) fn iban_typed(m: &RxMatch, text: &Text) -> Option<Match> {
    let raw = m.as_str(text);
    let rt = Text::new(raw);
    let mut cuts = vec![rt.len()];
    let seps = SEP.find_all(&rt, 0, rt.len());
    cuts.extend(seps.iter().rev().map(|g| g.start));
    for cut in cuts {
        let c: Vec<char> = strip_separators(rt.sub(0, cut)).chars().collect();
        if c.len() < 15 {
            break;
        }
        let head = slice_clamped(&c, 0, 2).iter().collect::<String>()
            + &validators::deleet(&slice_clamped(&c, 2, 4).iter().collect::<String>());
        let bban: String = slice_clamped(&c, 4, c.len()).iter().collect();
        let fixed = bban.replace('l', "1").replace('o', "0");
        let fc: Vec<char> = fixed.chars().collect();
        let bc: Vec<char> = bban.chars().collect();
        let cands = [
            head.clone() + &fixed.to_uppercase(),
            head.clone() + &validators::deleet(&bban),
            head.clone()
                + &(slice_clamped(&fc, 0, 4).iter().collect::<String>()).to_uppercase()
                + &validators::deleet(&slice_clamped(&bc, 4, bc.len()).iter().collect::<String>()),
        ];
        for cand in cands {
            if validators::iban(&cand) {
                return Some(Match::new(m.start, m.start + cut, "IBAN", cand, Reason::Checksum));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(s: &str) -> Vec<(usize, usize, String, Reason)> {
        let t = Text::new(s);
        let cues = Cues::new(&t, (2026, 1, 15), false);
        ibans(&t, &cues, &[]).into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect()
    }

    // DE43 3702 0500 0009 7385 46 is a synthetic IBAN with a valid check; ...47 fails it.

    #[test]
    fn a_valid_iban_is_found_in_any_case_and_grouping() {
        let want = |a, b| vec![(a, b, "IBAN".to_owned(), Reason::Checksum)];
        assert_eq!(find("IBAN DE43 3702 0500 0009 7385 46"), want(5, 32));
        assert_eq!(find("iban: de43-3702-0500-0009-7385-46."), want(6, 33));
        assert_eq!(find("pay to DE43370205000009738546 today"), want(7, 29));
    }

    #[test]
    fn a_labelled_iban_that_fails_the_check_is_unverified() {
        assert_eq!(find("IBAN: DE43 3702 0500 0009 7385 47"), [(6, 33, "IBAN_UNVERIFIED".to_owned(), Reason::Context)]);
        assert_eq!(find("account DE43370205000009738547").len(), 1, "an account word is a label too");
    }

    #[test]
    fn an_unlabelled_iban_that_fails_the_check_is_dropped() {
        assert!(find("ref DE43 3702 0500 0009 7385 47").is_empty());
    }

    #[test]
    fn length_and_country_vetoes() {
        assert!(find("IBAN DE43370205000009738546X").is_empty(), "runs on into an alphanumeric");
        assert!(find("IBAN QQ43370205000009738546").is_empty(), "unknown country");
        assert!(find("bank account no. DE4337020500000973854").is_empty(), "too short for DE");
    }

    #[test]
    fn non_ascii_text_keeps_code_point_offsets() {
        let s = "\u{fc}berweisung an \u{2192} DE43 3702 0500 0009 7385 46";
        let got = find(s);
        assert_eq!(got.len(), 1);
        let (a, b) = (got[0].0, got[0].1);
        assert_eq!(Text::new(s).sub(a, b), "DE43 3702 0500 0009 7385 46");
    }
}
