//! Surrogates: each detected value replaced by a fake of the same kind, country and written layout, drawn from a
//! keyed stream so the same value gets the same surrogate under the same key. `docs/surrogates.md` in the
//! repository has the per-type rules and what each profile keeps.
//!
//! Types without a rule here (people's and organisations' names, addresses, special categories, ...) keep a
//! placeholder.
mod generalise;
mod ids;
mod network;
mod payment;
mod phone;
mod render;
mod secret;
mod stream;
mod web;

#[cfg(test)]
mod tests;

pub(crate) use render::{render, Piece, Render};

use crate::engine::PlaceholderKey;
use crate::Error;
use openanonymizer_stdnum::Date;
use std::fmt;
use std::str::FromStr;
use stream::Stream;

/// The version of the surrogate generators. It changes whenever a generator or a bundled list changes, because
/// the surrogates of a key change with it.
pub const SURROGATE_VERSION: &str = "v1";

/// What a match is replaced by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Replace {
    /// A numbered placeholder, `<EMAIL_1>` (the default).
    #[default]
    Placeholder,
    /// A keyed placeholder, `<EMAIL_29cd89123721>`: needs a [placeholder key](crate::RedactorBuilder::placeholder_key).
    Keyed,
    /// A surrogate: a fake value of the same type and layout where a rule exists, a placeholder elsewhere.
    Surrogate,
}

impl Replace {
    /// The mode named `name`: `"placeholder"`, `"keyed"` or `"surrogate"`, as the bindings and the CLI spell it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Replace> {
        match name {
            "placeholder" => Some(Replace::Placeholder),
            "keyed" => Some(Replace::Keyed),
            "surrogate" => Some(Replace::Surrogate),
            _ => None,
        }
    }

    /// The name of the mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Replace::Placeholder => "placeholder",
            Replace::Keyed => "keyed",
            Replace::Surrogate => "surrogate",
        }
    }
}

/// How much of the original a surrogate keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SurrogateProfile {
    /// The default: the type, country and layout, but values designed to be invalid where the engine has the
    /// numbering plan or the check (wrong check digits, phone numbers outside the plan or in a fiction range,
    /// documentation IP ranges, `.example` domains). Not a guarantee: a phone of no known plan gets random digits.
    /// Formerly named `strict`.
    #[default]
    Invalid,
    /// Valid values of the same type and layout (a real-looking Spanish mobile, a valid DNI, IBAN or card of the
    /// same brand). Opt-in: a valid surrogate may be a real person's number. Formerly named `utility`.
    Valid,
}

impl SurrogateProfile {
    /// The profile named `name`: `"invalid"` or `"valid"`. None for any other name, the former names `"strict"`
    /// and `"utility"` included; [`str::parse`] gives an error that names the new one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<SurrogateProfile> {
        match name {
            "invalid" => Some(SurrogateProfile::Invalid),
            "valid" => Some(SurrogateProfile::Valid),
            _ => None,
        }
    }

    /// The name of the profile.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            SurrogateProfile::Invalid => "invalid",
            SurrogateProfile::Valid => "valid",
        }
    }

    /// The profile's part of a surrogate seed. It keeps the former names (`strict`, `utility`) so that a key gives
    /// the same surrogates as before the profiles were renamed: changing it would change every surrogate.
    pub(crate) const fn seed_tag(self) -> &'static str {
        match self {
            SurrogateProfile::Invalid => "strict",
            SurrogateProfile::Valid => "utility",
        }
    }
}

impl fmt::Display for SurrogateProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SurrogateProfile {
    type Err = Error;

    fn from_str(s: &str) -> Result<SurrogateProfile, Error> {
        SurrogateProfile::from_name(s).ok_or_else(|| Error::InvalidSurrogateProfile { value: s.to_owned() })
    }
}

/// The current name of a former profile name: `"strict"` is now `"invalid"`, `"utility"` is now `"valid"`. None
/// for any other name.
pub(crate) fn renamed_profile(former: &str) -> Option<&'static str> {
    match former {
        "strict" => Some(SurrogateProfile::Invalid.as_str()),
        "utility" => Some(SurrogateProfile::Valid.as_str()),
        _ => None,
    }
}

/// What a generator knows about the value it replaces.
pub(crate) struct Gen<'a> {
    /// The family: the type without `_CONT` or `_UNVERIFIED`.
    pub(crate) family: &'a str,
    pub(crate) profile: SurrogateProfile,
    pub(crate) today: Date,
    /// The value failed its check (`*_UNVERIFIED`): its surrogate fails it too, in either profile.
    pub(crate) unverified: bool,
}

type Generate = fn(&Gen<'_>, &str, &mut Stream<'_>) -> Option<String>;

/// The surrogate rule of a family.
#[derive(Clone, Copy)]
struct Family {
    name: &'static str,
    /// The engine types it covers.
    kinds: &'static [&'static str],
    generate: Generate,
    render: Render,
    /// A generalisation (many values, one result): never unique, never mapped back.
    generalises: bool,
    /// What a surrogate keeps of the original, invalid then valid.
    kept: [&'static [&'static str]; 2],
    /// Whether a surrogate passes the type's check, invalid then valid.
    validity: [&'static str; 2],
    /// What the surrogate of a value that failed its check (`<TYPE>_UNVERIFIED`) keeps and its validity, the same in
    /// either profile; None for a family without such a type.
    unverified: Option<(&'static [&'static str], &'static str)>,
}

const ID_KEPT: &[&str] = &["type", "layout", "class letter of an NIE"];
const CARD_KEPT: &[&str] = &["brand (first digit for a card of no known brand)", "length", "layout"];
const URL_KEPT: &[&str] = &["scheme", "platform path words", "query keys", "segment style"];
const SECRET_KEPT: &[&str] = &["documented provider prefix", "length", "separators", "alphabet"];
const PHONE_KEPT: &[&str] = &["calling code or trunk prefix", "length", "layout", "extension words and digit count"];
const PHONE_OUTSIDE: &str = "outside the numbering plan; random digits where no plan is known";
const IBAN_KEPT: &[&str] = &["country", "length", "layout"];
const IMEI_KEPT: &[&str] = &["length", "layout"];
const SECRET_VALIDITY: &str = "wrong checksum where the format has one";

static FAMILIES: &[Family] = &[
    Family {
        name: "PHONE",
        kinds: &["PHONE", "PHONE_UNVERIFIED"],
        generate: phone::generate,
        render: Render::Slots,
        generalises: false,
        kept: [
            PHONE_KEPT,
            &["calling code or trunk prefix", "length", "layout", "extension words and digit count", "number type"],
        ],
        validity: [
            "outside the numbering plan, or NANP 555-0100 to 0199; random digits where no plan is known",
            "valid in the numbering plan; random digits where no plan is known",
        ],
        unverified: Some((PHONE_KEPT, PHONE_OUTSIDE)),
    },
    Family {
        name: "IBAN",
        kinds: &["IBAN", "IBAN_UNVERIFIED"],
        generate: payment::iban,
        render: Render::Slots,
        generalises: false,
        kept: [IBAN_KEPT, IBAN_KEPT],
        validity: ["wrong mod-97 check digits", "valid, random bank code"],
        unverified: Some((IBAN_KEPT, "wrong mod-97 check digits")),
    },
    Family {
        name: "CARD",
        kinds: &["CARD", "CARD_UNVERIFIED"],
        generate: payment::card,
        render: Render::Slots,
        generalises: false,
        kept: [CARD_KEPT, CARD_KEPT],
        validity: ["processor test number, then failing the Luhn check", "passing the Luhn check"],
        unverified: Some((CARD_KEPT, "failing the Luhn check")),
    },
    Family {
        name: "EMAIL",
        kinds: &["EMAIL"],
        generate: web::email,
        render: Render::Email,
        generalises: false,
        kept: [&["local-part style and run lengths"], &["local-part style and run lengths", "free-mail provider"]],
        validity: ["reserved .example domain", "reserved .example domain"],
        unverified: None,
    },
    Family {
        name: "PROFILE_URL",
        kinds: &["PROFILE_URL"],
        generate: web::profile_url,
        render: Render::Plain,
        generalises: false,
        kept: [URL_KEPT, &["scheme", "platform path words", "query keys", "segment style", "platform"]],
        validity: ["reserved .example domain", "reserved .example domain"],
        unverified: None,
    },
    Family {
        name: "IP_ADDRESS",
        kinds: &["IP_ADDRESS"],
        generate: network::ip,
        render: Render::Plain,
        generalises: false,
        kept: [&["IP version"], &["IP version"]],
        validity: ["documentation range (RFC 5737, RFC 3849)", "documentation range (RFC 5737, RFC 3849)"],
        unverified: None,
    },
    Family {
        name: "MAC_ADDRESS",
        kinds: &["MAC_ADDRESS"],
        generate: network::mac,
        render: Render::Slots,
        generalises: false,
        kept: [&["layout"], &["layout"]],
        validity: ["locally administered unicast", "locally administered unicast"],
        unverified: None,
    },
    Family {
        name: "IMEI",
        kinds: &["IMEI", "IMEI_UNVERIFIED"],
        generate: network::imei,
        render: Render::Slots,
        generalises: false,
        kept: [IMEI_KEPT, &["length", "layout", "type allocation code (device model)"]],
        validity: ["failing the Luhn check", "passing the Luhn check"],
        unverified: Some((IMEI_KEPT, "failing the Luhn check")),
    },
    Family {
        name: "SECRET",
        kinds: &["SECRET", "SECRET_UNVERIFIED"],
        generate: secret::generate,
        render: Render::Plain,
        generalises: false,
        kept: [SECRET_KEPT, SECRET_KEPT],
        validity: [SECRET_VALIDITY, SECRET_VALIDITY],
        unverified: Some((SECRET_KEPT, SECRET_VALIDITY)),
    },
    Family {
        name: "DATE_OF_BIRTH",
        kinds: &["DATE_OF_BIRTH"],
        generate: generalise::birth_year,
        render: Render::Plain,
        generalises: true,
        kept: [&["year of birth, 90+ top-coded"], &["year of birth, 90+ top-coded"]],
        validity: ["generalised", "generalised"],
        unverified: None,
    },
    Family {
        name: "QUASI_AGE",
        kinds: &["QUASI_AGE"],
        generate: generalise::age_band,
        render: Render::DigitRun,
        generalises: true,
        kept: [&["ten-year age band, 90+ top-coded"], &["ten-year age band, 90+ top-coded"]],
        validity: ["generalised", "generalised"],
        unverified: None,
    },
];

/// The rule of a checksummed person identifier type.
fn person_id(kind: &'static str) -> Family {
    Family {
        name: kind,
        kinds: &[],
        generate: ids::generate,
        render: Render::Slots,
        generalises: false,
        kept: [ID_KEPT, ID_KEPT],
        validity: ["wrong check characters; random characters where no valid body is found", "valid check characters"],
        unverified: None,
    }
}

/// The rule for values of type `kind`, if it has one.
#[derive(Clone, Copy)]
pub(crate) struct Rule {
    family: Family,
    unverified: bool,
}

/// Attempts at a surrogate no other entry holds, before a placeholder takes its place.
const ATTEMPTS: u32 = 32;

impl Rule {
    /// The rule of `kind` (with or without its `_CONT` suffix).
    pub(crate) fn of(kind: &str) -> Option<Rule> {
        let kind = kind.strip_suffix("_CONT").unwrap_or(kind);
        let family = FAMILIES
            .iter()
            .find(|f| f.kinds.contains(&kind))
            .copied()
            .or_else(|| ids::types().find(|&t| t == kind).map(person_id))?;
        Some(Rule { family, unverified: kind.ends_with("_UNVERIFIED") })
    }

    pub(crate) fn render(&self) -> Render {
        self.family.render
    }

    /// Whether many values share one result, so it is neither unique nor mapped back.
    pub(crate) fn generalises(&self) -> bool {
        self.family.generalises
    }

    /// The surrogate of `value` under `key`: the first candidate `free` accepts, over [`ATTEMPTS`] attempts (a
    /// generalisation is always accepted). None when every attempt failed or collided.
    pub(crate) fn surrogate(
        &self,
        key: &PlaceholderKey,
        profile: SurrogateProfile,
        today: Date,
        value: &str,
        mut free: impl FnMut(&str) -> bool,
    ) -> Option<String> {
        let g = Gen { family: self.family.name, profile, today, unverified: self.unverified };
        let seed = stream::seed(key, profile, self.family.name, value);
        (0..ATTEMPTS).find_map(|attempt| {
            let candidate = (self.family.generate)(&g, value, &mut Stream::new(key, seed, attempt))?;
            (self.generalises() || free(&candidate)).then_some(candidate)
        })
    }
}

/// What the run manifest says about one type: its action, what it keeps and its validity under `profile`.
pub(crate) struct PolicyRow {
    pub(crate) kind: &'static str,
    pub(crate) action: &'static str,
    pub(crate) kept: &'static [&'static str],
    pub(crate) validity: &'static str,
}

/// The surrogate policy of `profile`: one row per type with a rule, in a fixed order.
pub(crate) fn policy(profile: SurrogateProfile) -> Vec<PolicyRow> {
    let i = usize::from(profile == SurrogateProfile::Valid);
    let row = |kind: &'static str, f: &Family| {
        let (kept, validity) = match f.unverified {
            Some(rule) if kind.ends_with("_UNVERIFIED") => rule,
            _ => (f.kept[i], f.validity[i]),
        };
        PolicyRow { kind, action: if f.generalises { "generalise" } else { "surrogate" }, kept, validity }
    };
    let mut rows: Vec<PolicyRow> = FAMILIES.iter().flat_map(|f| f.kinds.iter().map(move |&k| row(k, f))).collect();
    rows.extend(ids::types().map(|k| row(k, &person_id(k))));
    rows.sort_by_key(|r| r.kind);
    rows
}

/// The forms a value of type `kind` is compared by for collisions: its letters and digits ([`compact`]), and for a
/// phone number the calling code and national number of each plan that reads it, so one number written in two
/// notations is one value.
pub(crate) fn forms(kind: &str, value: &str) -> Vec<String> {
    let mut forms = vec![compact(value)];
    if Rule::of(kind).is_some_and(|r| r.family.name == "PHONE") {
        forms.extend(phone::canonical(value));
    }
    forms
}

/// The canonical forms of `value` read as a phone number: none when it is not one.
pub(crate) fn phone_forms(value: &str) -> Vec<String> {
    phone::canonical(value)
}

/// A value's letters and digits as compared for collisions: decimal digits of any script as ASCII, letters in
/// capitals.
pub(crate) fn compact(s: &str) -> String {
    s.chars()
        .filter_map(|c| {
            if let Some(d) = c.to_digit(10).or_else(|| openanonymizer_stdnum::unicode::decimal_value(c)) {
                return char::from_digit(d, 10);
            }
            c.is_alphanumeric().then(|| c.to_uppercase().next().unwrap_or(c))
        })
        .collect()
}

/// The Luhn check digit of `body` (a number without its last digit).
pub(crate) fn luhn_digit(body: &str) -> char {
    let sum: u32 = body
        .chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .enumerate()
        .map(|(i, d)| if i % 2 == 0 { (d * 2) / 10 + (d * 2) % 10 } else { d })
        .sum();
    char::from_digit((10 - sum % 10) % 10, 10).unwrap_or('0')
}
