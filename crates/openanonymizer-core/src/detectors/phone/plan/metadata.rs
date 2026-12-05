//! The numbering-plan tables (`data.rs`, generated) and their patterns, compiled on first use.

use super::data::{COUNTRY_CODES, NON_GEO, NUMBER_PATTERNS, PREFIX_PATTERNS, REGIONS};
use regex::{Regex, RegexBuilder};
use std::sync::{LazyLock, OnceLock};

/// The region code of the non-geographical entities (UN M.49 "world": +800, +808, +870, ...).
pub(super) const NON_GEO_REGION: &str = "001";

/// The types of number a plan describes, besides the general description.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberType {
    FixedLine,
    Mobile,
    TollFree,
    PremiumRate,
    SharedCost,
    PersonalNumber,
    Voip,
    Pager,
    Uan,
    Voicemail,
    /// Fixed-line and mobile numbers of the plan cannot be told apart.
    FixedLineOrMobile,
    /// No description of the plan matches.
    Unknown,
}

impl NumberType {
    /// The described types in the order of [`Plan::types`].
    const DESCRIBED: [NumberType; 10] = [
        NumberType::FixedLine,
        NumberType::Mobile,
        NumberType::TollFree,
        NumberType::PremiumRate,
        NumberType::SharedCost,
        NumberType::PersonalNumber,
        NumberType::Voip,
        NumberType::Pager,
        NumberType::Uan,
        NumberType::Voicemail,
    ];
}

/// A number description: a national-number pattern (index into the number patterns) and the possible lengths of
/// the national significant number, in increasing order.
#[derive(Debug)]
pub(super) struct Desc {
    pub pattern: u16,
    pub lengths: &'static [u8],
    pub local_only: &'static [u8],
}

impl Desc {
    /// The national significant number `nsn` (ASCII digits) is of this description: a possible length (when the
    /// description lists any) and a full match of its pattern.
    pub(super) fn matches(&self, nsn: &str) -> bool {
        let n = nsn.len();
        if !self.lengths.is_empty() && !self.lengths.iter().any(|&l| usize::from(l) == n) {
            return false;
        }
        self.matches_pattern(nsn)
    }

    /// The national-number pattern matches all of `nsn`.
    pub(super) fn matches_pattern(&self, nsn: &str) -> bool {
        number_rx(self.pattern).is_match(nsn)
    }
}

/// The numbering plan of a region or of a non-geographical entity.
#[derive(Debug)]
pub(super) struct Plan {
    pub id: &'static str,
    pub country_code: u16,
    /// prefix pattern: the international (IDD) prefix
    pub international_prefix: Option<u16>,
    /// the national (trunk) prefix, as dialled ("0", "06", "8")
    pub national_prefix: Option<&'static str>,
    /// prefix pattern: what national parsing strips (trunk prefix, carrier codes); the national prefix if not set
    pub national_prefix_for_parsing: Option<u16>,
    /// the replacement of the national prefix for parsing (`$1` refers to its groups)
    pub national_prefix_transform_rule: Option<&'static str>,
    /// prefix pattern: the leading digits of the region's numbers, where regions share a calling code
    pub leading_digits: Option<u16>,
    pub same_mobile_and_fixed_line: bool,
    pub general: Desc,
    /// the descriptions of the types in [`NumberType::DESCRIBED`] order
    pub types: [Option<Desc>; 10],
}

impl Plan {
    fn desc(&self, t: NumberType) -> Option<&Desc> {
        let i = NumberType::DESCRIBED.iter().position(|&d| d == t)?;
        self.types[i].as_ref()
    }

    /// The type of the national significant number `nsn` in this plan (libphonenumber's `getNumberTypeHelper`):
    /// the general description first, then the special-rate and service types, then fixed line / mobile.
    pub(super) fn number_type(&self, nsn: &str) -> NumberType {
        use NumberType::{
            FixedLine, FixedLineOrMobile, Mobile, Pager, PersonalNumber, PremiumRate, SharedCost, TollFree, Uan,
            Unknown, Voicemail, Voip,
        };
        if !self.general.matches(nsn) {
            return Unknown;
        }
        let is = |t: NumberType| self.desc(t).is_some_and(|d| d.matches(nsn));
        for t in [PremiumRate, TollFree, SharedCost, Voip, PersonalNumber, Pager, Uan, Voicemail] {
            if is(t) {
                return t;
            }
        }
        if is(FixedLine) {
            return if self.same_mobile_and_fixed_line || is(Mobile) { FixedLineOrMobile } else { FixedLine };
        }
        if !self.same_mobile_and_fixed_line && is(Mobile) {
            return Mobile;
        }
        Unknown
    }
}

/// The plan of `region` (an upper-case region code; not "001").
pub(super) fn plan_for_region(region: &str) -> Option<&'static Plan> {
    REGIONS.binary_search_by(|p| p.id.cmp(region)).ok().map(|i| &REGIONS[i])
}

/// The plan of a non-geographical entity by its calling code.
fn plan_for_non_geo(country_code: u16) -> Option<&'static Plan> {
    NON_GEO.binary_search_by_key(&country_code, |p| p.country_code).ok().map(|i| &NON_GEO[i])
}

/// The plan of `region`, or of the non-geographical entity `country_code` when `region` is "001".
pub(super) fn plan_for_region_or_code(country_code: u16, region: &str) -> Option<&'static Plan> {
    if region == NON_GEO_REGION {
        plan_for_non_geo(country_code)
    } else {
        plan_for_region(region)
    }
}

/// The regions of a calling code, the main region first ("001" for a non-geographical entity).
pub(super) fn regions_for_country_code(country_code: u16) -> Option<&'static [&'static str]> {
    COUNTRY_CODES.binary_search_by_key(&country_code, |&(cc, _)| cc).ok().map(|i| COUNTRY_CODES[i].1)
}

fn compile(pattern: &str) -> Regex {
    // ASCII digits only: the patterns are matched against normalised digit strings
    RegexBuilder::new(pattern)
        .unicode(false)
        .build()
        .unwrap_or_else(|e| panic!("phone metadata pattern {pattern:?}: {e}"))
}

fn cache(n: usize) -> Box<[OnceLock<Regex>]> {
    (0..n).map(|_| OnceLock::new()).collect()
}

static NUMBER_RX: LazyLock<Box<[OnceLock<Regex>]>> = LazyLock::new(|| cache(NUMBER_PATTERNS.len()));
static PREFIX_RX: LazyLock<Box<[OnceLock<Regex>]>> = LazyLock::new(|| cache(PREFIX_PATTERNS.len()));

/// Number pattern `i`, anchored at both ends (a full match).
fn number_rx(i: u16) -> &'static Regex {
    let i = usize::from(i);
    NUMBER_RX[i].get_or_init(|| compile(&format!("^(?:{})$", NUMBER_PATTERNS[i])))
}

/// Prefix pattern `i`, anchored at the start (a match at the start of the string).
pub(super) fn prefix_rx(i: u16) -> &'static Regex {
    let i = usize::from(i);
    PREFIX_RX[i].get_or_init(|| compile(&format!("^(?:{})", PREFIX_PATTERNS[i])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        for i in 0..NUMBER_PATTERNS.len() {
            let _ = number_rx(u16::try_from(i).unwrap());
        }
        for i in 0..PREFIX_PATTERNS.len() {
            let _ = prefix_rx(u16::try_from(i).unwrap());
        }
    }

    #[test]
    fn tables_are_sorted_and_complete() {
        assert!(REGIONS.windows(2).all(|w| w[0].id < w[1].id));
        assert!(NON_GEO.windows(2).all(|w| w[0].country_code < w[1].country_code));
        assert!(COUNTRY_CODES.windows(2).all(|w| w[0].0 < w[1].0));
        for p in REGIONS.iter().chain(&NON_GEO) {
            // the length checks read the first and last possible length of the general description
            assert!(!p.general.lengths.is_empty(), "{}", p.id);
            let regions = regions_for_country_code(p.country_code).unwrap();
            assert!(regions.contains(&p.id) || p.id == NON_GEO_REGION);
        }
    }

    #[test]
    fn lookups() {
        let gb = plan_for_region("GB").unwrap();
        assert_eq!((gb.country_code, gb.national_prefix), (44, Some("0")));
        assert_eq!(regions_for_country_code(44).unwrap()[0], "GB");
        assert_eq!(regions_for_country_code(1).unwrap()[0], "US");
        assert_eq!(plan_for_region_or_code(800, NON_GEO_REGION).unwrap().country_code, 800);
        assert!(plan_for_region("ZZ").is_none());
        assert!(regions_for_country_code(999).is_none());
    }

    #[test]
    fn number_types() {
        let gb = plan_for_region("GB").unwrap();
        assert_eq!(gb.number_type("7400123456"), NumberType::Mobile);
        assert_eq!(gb.number_type("2012345678"), NumberType::FixedLine);
        assert_eq!(gb.number_type("8001234567"), NumberType::TollFree);
        assert_eq!(gb.number_type("12"), NumberType::Unknown);
        let us = plan_for_region("US").unwrap();
        assert_eq!(us.number_type("2015550123"), NumberType::FixedLineOrMobile);
    }
}
