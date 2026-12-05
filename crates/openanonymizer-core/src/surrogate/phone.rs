//! Phone numbers: the same calling code, national number length and written layout. Invalid draws a number the
//! plan does not accept, or for a number only the NANP (+1) accepts one of the fiction numbers NXX-555-0100 to
//! 0199; valid draws a number the plan accepts, of the same type (mobile, fixed line, ...).
//!
//! A number written without its calling code may be valid in several of the engine's national plans (a Mexican
//! number is also a valid US one): its surrogate keeps validity and type in each of them under valid, and is
//! valid in none of them under invalid.
use super::stream::Stream;
use super::{Gen, SurrogateProfile};
use crate::detectors::phone::plan::{self, NumberType, PhoneNumber};
use crate::detectors::phone::REGIONS;

/// Draws before giving up on a number of the wanted kind.
const DRAWS: usize = 2000;

/// The calling code of the North American Numbering Plan.
const NANP: u16 = 1;

/// A number of a known plan: its calling code, national significant number and type, and for a number written
/// without its calling code the type it has in each national plan that accepts it.
struct Located {
    country_code: u16,
    nsn: String,
    kind: NumberType,
    national: Vec<(&'static str, NumberType)>,
}

/// The numbers `value` reads as: the one of its calling code when it has one, else one per national plan that
/// accepts it, in the order the national finder tries them.
fn readings(value: &str) -> Vec<(Option<&'static str>, PhoneNumber)> {
    if value.starts_with('+') {
        return plan::parse(value, None).ok().filter(plan::is_possible).map(|n| (None, n)).into_iter().collect();
    }
    REGIONS
        .iter()
        .filter_map(|&r| plan::parse(value, Some(r)).ok().filter(plan::is_valid).map(|n| (Some(r), n)))
        .collect()
}

/// The plan of `value`, its first reading.
fn locate(value: &str) -> Option<Located> {
    let readings = readings(value);
    let (_, first) = readings.first()?;
    let national = readings.iter().filter_map(|(r, n)| Some((*r)?).map(|r| (r, plan::number_type(n)))).collect();
    let nsn = first.national_significant_number();
    Some(Located { country_code: first.country_code, kind: plan::number_type(first), nsn, national })
}

/// The canonical forms of a phone number, `+` calling code and national significant number: one per reading, so
/// one number written in two notations shares a form.
pub(crate) fn canonical(value: &str) -> Vec<String> {
    readings(value)
        .into_iter()
        .map(|(_, n)| format!("+{}{}", n.country_code, n.national_significant_number()))
        .collect()
}

fn number(country_code: u16, nsn: &str) -> Option<PhoneNumber> {
    plan::parse(&format!("+{country_code}{nsn}"), None).ok()
}

/// Whether a national plan with a calling code other than the NANP's accepts `candidate`.
fn valid_outside_nanp(candidate: &str) -> bool {
    readings(candidate).iter().any(|(_, n)| n.country_code != NANP)
}

/// The international prefix ("+", "00" or the NANP's "011") and calling code that a number of no known plan is
/// written with: "+34" of "+3461234567", "0034" of "003461234567", "01134" of "0113461234567"; the '+' or "00"
/// alone when no calling code follows, nothing for a "011" that no calling code follows. A national number of no
/// known plan that starts with "011" and a calling code ("0113 4..." in Leeds) keeps those digits too: most plans
/// allow so many lengths that a possible one tells nothing about how the number was meant.
pub(super) fn international_prefix(value: &str, digits: &str) -> String {
    let idd = if value.starts_with('+') {
        Some("+")
    } else if digits.starts_with("00") {
        Some("00")
    } else if digits.starts_with("011") {
        Some("011")
    } else {
        None
    };
    let Some(idd) = idd else { return String::new() };
    let after = if idd == "+" { digits } else { &digits[idd.len()..] };
    match plan::calling_code(after) {
        Some(code) => format!("{idd}{code}"),
        None if idd == "011" => String::new(),
        None => idd.to_string(),
    }
}

/// A surrogate in the form of `value`: its digits before the national number (calling code or trunk prefix) kept,
/// the national number drawn again. A number of no known plan (a length its plan does not allow) keeps the
/// international prefix ('+', "00", "011") and calling code it is written with and gets random digits of the same
/// count after them, in no known plan either.
pub(crate) fn generate(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let plus = if value.starts_with('+') { "+" } else { "" };
    let Some(at) = locate(value).filter(|at| digits.ends_with(&at.nsn)) else {
        let prefix = international_prefix(value, &digits);
        let rest = digits.len() + plus.len() - prefix.len();
        return (0..DRAWS).map(|_| format!("{prefix}{}", s.digits(rest))).find(|c| locate(c).is_none());
    };
    let prefix = format!("{plus}{}", &digits[..digits.len() - at.nsn.len()]);
    let nanp_only = at.country_code == NANP && at.nsn.len() == 10 && !valid_outside_nanp(value);
    let nsn = match g.profile {
        _ if g.unverified => outside_plans(&at, &prefix, s),
        SurrogateProfile::Invalid if nanp_only => fiction(&prefix, s),
        SurrogateProfile::Invalid => outside_plans(&at, &prefix, s),
        SurrogateProfile::Valid => same_type(&at, &prefix, s),
    }?;
    Some(format!("{prefix}{nsn}"))
}

/// A NANP fiction number: a random area code, then 555-0100 to 555-0199, that no other national plan accepts.
fn fiction(prefix: &str, s: &mut Stream<'_>) -> Option<String> {
    (0..DRAWS)
        .map(|_| {
            let area = format!("{}{}{}", s.pick(&['2', '3', '4', '5', '6', '7', '8', '9']), s.below(9), s.digit());
            format!("{area}55501{}", s.digits(2))
        })
        .find(|nsn| !valid_outside_nanp(&format!("{prefix}{nsn}")))
}

/// A national number of the same length that the plan of the calling code does not accept, nor (for a number
/// written without its calling code) any of the engine's national plans.
fn outside_plans(at: &Located, prefix: &str, s: &mut Stream<'_>) -> Option<String> {
    (0..DRAWS).map(|_| s.digits(at.nsn.len())).find(|nsn| {
        let national = !prefix.starts_with('+') && locate(&format!("{prefix}{nsn}")).is_some();
        !national && number(at.country_code, nsn).is_none_or(|n| !plan::is_valid(&n))
    })
}

/// A national number of the same length, valid in the plan and of the same type; for a number written without its
/// calling code, valid and of the same type in every national plan that accepts the original.
fn same_type(at: &Located, prefix: &str, s: &mut Stream<'_>) -> Option<String> {
    (0..DRAWS).map(|_| s.digits(at.nsn.len())).find(|nsn| {
        if at.national.is_empty() {
            return number(at.country_code, nsn)
                .is_some_and(|n| plan::is_valid(&n) && plan::number_type(&n) == at.kind);
        }
        let candidate = format!("{prefix}{nsn}");
        at.national.iter().all(|&(region, kind)| {
            plan::parse(&candidate, Some(region)).is_ok_and(|n| plan::is_valid(&n) && plan::number_type(&n) == kind)
        })
    })
}

/// Whether `value` is a valid number of its plan, and its type (for tests).
#[cfg(test)]
pub(crate) fn validity(value: &str) -> (bool, Option<NumberType>, Option<u16>) {
    let n = if value.starts_with('+') {
        plan::parse(value, None).ok()
    } else {
        REGIONS.iter().find_map(|&r| plan::parse(value, Some(r)).ok().filter(plan::is_valid))
    };
    match n {
        Some(n) => (plan::is_valid(&n), Some(plan::number_type(&n)), Some(n.country_code)),
        None => (false, None, None),
    }
}

/// Whether `value` is valid in national plan `region`, and its type there (for tests).
#[cfg(test)]
pub(crate) fn validity_in(value: &str, region: &str) -> Option<NumberType> {
    plan::parse(value, Some(region)).ok().filter(plan::is_valid).map(|n| plan::number_type(&n))
}
