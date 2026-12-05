//! A written national-format number against numbering plans: valid or possible in one of the plans the engine
//! knows, valid in given plans, valid as written (with the plan's trunk prefix), a mobile number of a plan.

use super::plan::{self, NumberType};
use std::cell::RefCell;
use std::collections::HashMap;

/// The plans a national-format number is checked against when nothing names its country.
pub(crate) const REGIONS: [&str; 36] = [
    "US", "CA", "GB", "ES", "MX", "AR", "CO", "CL", "BR", "PT", "FR", "DE", "AT", "CH", "IT", "NL", "BE", "SE", "NO",
    "DK", "FI", "CZ", "HU", "TR", "RU", "IL", "SA", "AE", "EG", "IN", "TH", "JP", "KR", "CN", "TW", "HK",
];

/// Verdicts of [`valid_or_possible`] kept per thread: the same candidates come back in the views of a text and in
/// texts of the same conversation.
const CACHE_SIZE: usize = 8192;

thread_local! {
    static VERDICTS: RefCell<HashMap<String, (bool, bool)>> = RefCell::new(HashMap::new());
}

/// (valid in one of [`REGIONS`], possible in one of them) for `raw` read as a national number of each.
pub(super) fn valid_or_possible(raw: &str) -> (bool, bool) {
    if let Some(v) = VERDICTS.with(|c| c.borrow().get(raw).copied()) {
        return v;
    }
    let v = check_regions(raw);
    VERDICTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_SIZE {
            c.clear();
        }
        c.insert(raw.to_string(), v);
    });
    v
}

fn check_regions(raw: &str) -> (bool, bool) {
    let mut possible = false;
    for r in REGIONS {
        let Ok(n) = plan::parse(raw, Some(r)) else { continue };
        if plan::is_valid(&n) {
            return (true, true);
        }
        possible = possible || plan::is_possible(&n);
    }
    (false, possible)
}

/// `raw` read as a national number of one of `regions` is valid there.
pub(super) fn valid_in(raw: &str, regions: &[&str]) -> bool {
    regions.iter().any(|&r| plan::parse(raw, Some(r)).is_ok_and(|n| plan::is_valid(&n)))
}

/// `digits` start with the plan's trunk prefix: the current one, or another one the plan still parses (Lithuania
/// moved from 8 to 0 in 2025, and "8 612 48273" is still how most people write a number). A trunk prefix has one
/// or two digits; a longer match is a carrier code.
fn has_trunk(digits: &str, region: &str) -> bool {
    digits.starts_with(plan::national_prefix(region))
        || plan::national_prefix_for_parsing_len(region, digits).is_some_and(|n| (1..=2).contains(&n))
}

fn digits(raw: &str) -> String {
    raw.chars().filter(|&c| crate::text::chars::is_decimal(c)).collect()
}

/// Valid in one of `regions` as written: in a plan with a trunk prefix a domestic number is written with it ("03
/// 441 2345" in New Zealand), so digits without it are not that plan's number ("34412345").
pub(super) fn written_in(raw: &str, regions: &[&str]) -> bool {
    if raw.starts_with(['+', '(']) || raw.starts_with("00") {
        return valid_in(raw, regions);
    }
    let d = digits(raw);
    let with_trunk: Vec<&str> = regions.iter().copied().filter(|r| has_trunk(&d, r)).collect();
    valid_in(raw, &with_trunk)
}

/// A mobile number (or a number the plan cannot tell from one) of one of `regions`, written with that plan's
/// trunk prefix.
pub(super) fn mobile_in(raw: &str, regions: &[&str]) -> bool {
    let d = digits(raw);
    regions.iter().filter(|r| has_trunk(&d, r)).any(|&r| {
        plan::parse(raw, Some(r)).is_ok_and(|n| {
            plan::is_valid(&n) && matches!(plan::number_type(&n), NumberType::Mobile | NumberType::FixedLineOrMobile)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_of_a_written_number() {
        assert_eq!(valid_or_possible("020 7946 0958"), (true, true));
        // a local-only length in some plan
        assert_eq!(valid_or_possible("1234"), (false, true));
        assert_eq!(valid_or_possible("1"), (false, false));
        assert!(valid_in("612 345 678", &["ES"]));
        assert!(!valid_in("612 345 678", &["DK"]));
    }

    #[test]
    fn a_trunk_plan_needs_its_trunk_prefix() {
        assert!(written_in("0612345678", &["NL"]));
        assert!(!written_in("612345678", &["NL"]));
        // no trunk prefix in Denmark's plan
        assert!(written_in("41234567", &["DK"]));
        // the former Lithuanian trunk prefix is still parsed
        assert!(written_in("861248273", &["LT"]));
    }

    #[test]
    fn mobile_numbers() {
        assert!(mobile_in("07400123456", &["GB"]));
        assert!(!mobile_in("02079460958", &["GB"]));
        assert!(!mobile_in("7400123456", &["GB"]), "without the trunk prefix");
    }
}
