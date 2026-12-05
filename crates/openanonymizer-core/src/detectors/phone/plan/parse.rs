//! Parsing a written number into a calling code and a national significant number (libphonenumber's `parse`).
//!
//! The input is what the engine's phone candidates can hold: decimal digits, a leading `+` and the separators
//! space, `-`, `.`, `/`, `(`, `)`, U+2010, U+2212 and U+30FC. Every other character is rejected
//! ([`ParseError::Unsupported`]) rather than interpreted, so the extension, RFC 3966 and vanity-number paths of
//! libphonenumber, which need letters, `;`, `#`, `,` or `~`, never apply.

use super::metadata::{plan_for_region, plan_for_region_or_code, prefix_rx, regions_for_country_code, Plan};
use super::PhoneNumber;

/// The shortest and longest national significant number.
const MIN_NSN: usize = 2;
const MAX_NSN: usize = 17;
/// Calling codes have at most three digits.
const MAX_COUNTRY_CODE: usize = 3;
/// Longer input is rejected outright.
const MAX_INPUT: usize = 250;

/// Why a written number does not parse (libphonenumber's `NumberParseException` kinds, plus `Unsupported`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Too few digits, or digits in a layout no number has.
    NotANumber,
    /// No known calling code after `+` or the international prefix, or no region to parse a national number in.
    InvalidCountryCode,
    /// Nothing left after the international prefix.
    TooShortAfterIdd,
    /// The national significant number is shorter than two digits.
    TooShortNsn,
    /// More than 250 characters, or a national significant number longer than 17 digits.
    TooLong,
    /// A character outside the supported input (see the module documentation).
    Unsupported,
}

/// The separators a written number may contain besides digits and a leading '+'.
const SEPARATORS: &[char] = &[' ', '-', '.', '/', '(', ')', '\u{2010}', '\u{2212}', '\u{30fc}'];

fn digit_value(c: char) -> Option<u32> {
    c.to_digit(10).or_else(|| openanonymizer_stdnum::unicode::decimal_value(c))
}

fn is_plus(c: char) -> bool {
    c == '+' || c == '\u{ff0b}'
}

/// The digits of `s` as ASCII, everything else dropped (`normalizeDigitsOnly`).
fn digits_only(s: &str) -> String {
    s.chars().filter_map(digit_value).filter_map(|d| char::from_digit(d, 10)).collect()
}

/// `extractPossibleNumber`: from the first '+' or digit, without trailing characters that are neither alphanumeric
/// nor '#'.
fn possible_number(s: &str) -> &str {
    let Some(start) = s.find(|c: char| is_plus(c) || digit_value(c).is_some()) else { return "" };
    let s = &s[start..];
    s.trim_end_matches(|c: char| c == '_' || c != '#' && !crate::text::chars::is_alphanumeric(c))
}

/// `isViablePhoneNumber` on the supported input: exactly two digits, or leading plus signs and then at least
/// three digits among separators.
fn viable(s: &str) -> bool {
    if s.chars().count() < MIN_NSN {
        return false;
    }
    if s.chars().count() == 2 && s.chars().all(|c| digit_value(c).is_some()) {
        return true;
    }
    let rest = s.trim_start_matches(is_plus);
    !rest.contains(is_plus) && rest.chars().filter(|&c| digit_value(c).is_some()).count() >= 3
}

/// Where the calling code of a parsed number came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Plus,
    Idd,
    DefaultCountry,
}

/// `maybeStripInternationalPrefixAndNormalize`: strips a leading '+' or the plan's international prefix and
/// returns the remaining digits.
fn strip_international_prefix(number: &str, idd: Option<u16>) -> (Source, String) {
    if number.is_empty() {
        return (Source::DefaultCountry, String::new());
    }
    if number.starts_with(is_plus) {
        return (Source::Plus, digits_only(number.trim_start_matches(is_plus)));
    }
    let digits = digits_only(number);
    if let Some(m) = idd.and_then(|i| prefix_rx(i).find(&digits)) {
        // a 0 right after the prefix is a trunk prefix, not the start of a calling code
        if !digits[m.end()..].starts_with('0') {
            return (Source::Idd, digits[m.end()..].to_string());
        }
    }
    (Source::DefaultCountry, digits)
}

/// `extractCountryCode`: the shortest prefix of one to three digits that is a calling code, and the rest.
pub(super) fn split_country_code(digits: &str) -> Option<(u16, &str)> {
    if digits.is_empty() || digits.starts_with('0') {
        return None;
    }
    (1..=digits.len().min(MAX_COUNTRY_CODE)).find_map(|i| {
        let cc: u16 = digits[..i].parse().ok()?;
        regions_for_country_code(cc).map(|_| (cc, &digits[i..]))
    })
}

/// The national significant number `number` with the plan's national prefix (and carrier code) removed, when
/// that leaves a number the plan describes (`maybeStripNationalPrefixAndCarrierCode`).
pub(super) fn strip_national_prefix(number: &str, plan: &Plan) -> String {
    let Some(npfp) = plan.national_prefix_for_parsing else { return number.to_string() };
    if number.is_empty() {
        return String::new();
    }
    let rx = prefix_rx(npfp);
    let Some(caps) = rx.captures(number) else { return number.to_string() };
    let end = caps.get(0).map_or(0, |m| m.end());
    let viable_original = plan.general.matches_pattern(number);
    let groups = caps.len() - 1;
    let last_group_matched = groups > 0 && caps.get(groups).is_some();
    let stripped = match plan.national_prefix_transform_rule {
        Some(rule) if last_group_matched => transform(number, &caps, end, rule),
        _ => number[end..].to_string(),
    };
    if viable_original && !plan.general.matches_pattern(&stripped) {
        return number.to_string();
    }
    stripped
}

/// The number with its national prefix match replaced by `rule`, whose `$n` stand for the match's groups.
fn transform(number: &str, caps: &regex::Captures<'_>, end: usize, rule: &str) -> String {
    let mut out = String::new();
    let mut chars = rule.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek().and_then(|d| d.to_digit(10))) {
            ('$', Some(g)) => {
                chars.next();
                out.push_str(caps.get(g as usize).map_or("", |m| m.as_str()));
            }
            _ => out.push(c),
        }
    }
    out + &number[end..]
}

/// `testNumberLength` against the general description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Length {
    Possible,
    PossibleLocalOnly,
    TooShort,
    TooLong,
    Invalid,
}

pub(super) fn test_length(nsn: &str, plan: &Plan) -> Length {
    let lengths = plan.general.lengths;
    let n = nsn.len();
    let has = |v: &[u8]| v.iter().any(|&l| usize::from(l) == n);
    if has(plan.general.local_only) {
        return Length::PossibleLocalOnly;
    }
    let (min, max) = (usize::from(lengths[0]), usize::from(lengths[lengths.len() - 1]));
    if n == min || has(&lengths[1..]) {
        Length::Possible
    } else if n < min {
        Length::TooShort
    } else if n > max {
        Length::TooLong
    } else {
        Length::Invalid
    }
}

/// `maybeExtractCountryCode`: the calling code written in `number` (after '+', the international prefix, or the
/// default plan's own calling code without either) and the national number after it; `(0, "")` when none is
/// written.
fn extract_country_code(number: &str, plan: Option<&Plan>) -> Result<(u16, String), ParseError> {
    if number.is_empty() {
        return Ok((0, String::new()));
    }
    let (source, full) = strip_international_prefix(number, plan.and_then(|p| p.international_prefix));
    if source != Source::DefaultCountry {
        if full.len() <= MIN_NSN {
            return Err(ParseError::TooShortAfterIdd);
        }
        return split_country_code(&full)
            .map(|(cc, rest)| (cc, rest.to_string()))
            .ok_or(ParseError::InvalidCountryCode);
    }
    if let Some(plan) = plan {
        let cc = plan.country_code.to_string();
        if let Some(rest) = full.strip_prefix(&cc) {
            let national = strip_national_prefix(rest, plan);
            let general = &plan.general;
            if !general.matches_pattern(&full) && general.matches_pattern(&national)
                || test_length(&full, plan) == Length::TooLong
            {
                return Ok((plan.country_code, national));
            }
        }
    }
    Ok((0, String::new()))
}

/// Parses `number` as written in `region` (an upper-case region code), or as an international number when
/// `region` is `None` (then it must start with '+').
///
/// # Errors
/// A [`ParseError`] when `number` is too long, not a number, has no known calling code, or leaves too few or too
/// many digits for a national significant number.
pub fn parse(number: &str, region: Option<&str>) -> Result<PhoneNumber, ParseError> {
    if number.chars().count() > MAX_INPUT {
        return Err(ParseError::TooLong);
    }
    if !number.chars().all(|c| is_plus(c) || digit_value(c).is_some() || SEPARATORS.contains(&c)) {
        return Err(ParseError::Unsupported);
    }
    let national = possible_number(number);
    if !viable(national) {
        return Err(ParseError::NotANumber);
    }
    let mut plan = region.and_then(plan_for_region);
    if plan.is_none() && !national.starts_with(is_plus) {
        return Err(ParseError::InvalidCountryCode);
    }
    let (mut cc, mut nsn) = match extract_country_code(national, plan) {
        Err(ParseError::InvalidCountryCode) if national.starts_with(is_plus) => {
            match extract_country_code(national.trim_start_matches(is_plus), plan)? {
                (0, _) => return Err(ParseError::InvalidCountryCode),
                found => found,
            }
        }
        other => other?,
    };
    if cc != 0 {
        let number_region = regions_for_country_code(cc).map_or("ZZ", |r| r[0]);
        if Some(number_region) != region {
            plan = plan_for_region_or_code(cc, number_region);
        }
    } else {
        nsn.push_str(&digits_only(national));
        if let Some(p) = plan {
            cc = p.country_code;
        }
    }
    if nsn.len() < MIN_NSN {
        return Err(ParseError::TooShortNsn);
    }
    if let Some(plan) = plan {
        let stripped = strip_national_prefix(&nsn, plan);
        if !matches!(test_length(&stripped, plan), Length::TooShort | Length::PossibleLocalOnly | Length::Invalid) {
            nsn = stripped;
        }
    }
    if nsn.len() < MIN_NSN {
        return Err(ParseError::TooShortNsn);
    }
    if nsn.len() > MAX_NSN {
        return Err(ParseError::TooLong);
    }
    Ok(PhoneNumber::from_nsn(cc, &nsn))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(s: &str, region: Option<&str>) -> (u16, String) {
        let n = parse(s, region).unwrap();
        (n.country_code, n.national_significant_number())
    }

    #[test]
    fn international_numbers() {
        assert_eq!(parsed("+44 20 7946 0958", None), (44, "2079460958".into()));
        assert_eq!(parsed("+39 06 1234 5678", None), (39, "0612345678".into()));
        assert_eq!(parse("+39 06 1234 5678", None).unwrap().national_number, 612_345_678);
        assert_eq!(parse("0044 20 7946 0958", None), Err(ParseError::InvalidCountryCode));
        assert_eq!(parse("+0 123 456", None), Err(ParseError::InvalidCountryCode));
        assert_eq!(parse("+1", None), Err(ParseError::NotANumber));
    }

    #[test]
    fn national_numbers_lose_their_trunk_prefix() {
        assert_eq!(parsed("020 7946 0958", Some("GB")), (44, "2079460958".into()));
        assert_eq!(parsed("06 12 34 56 78", Some("FR")), (33, "612345678".into()));
        assert_eq!(parsed("8 612 48273", Some("LT")), (370, "61248273".into()));
        // the international prefix of the region, then a calling code
        assert_eq!(parsed("0049 30 1234567", Some("GB")), (49, "301234567".into()));
    }

    #[test]
    fn unsupported_and_malformed_input() {
        assert_eq!(parse("020 7946 0958 ext 12", Some("GB")), Err(ParseError::Unsupported));
        assert_eq!(parse("1", Some("GB")), Err(ParseError::NotANumber));
        assert_eq!(parse("020 7946", None), Err(ParseError::InvalidCountryCode));
        assert_eq!(parse("1234567890123456789", Some("DE")), Err(ParseError::TooLong));
    }
}
