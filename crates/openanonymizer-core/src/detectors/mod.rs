//! The detectors: each finds one family of personal data and reports it as [`Match`]es.
//!
//! The identifier detectors share one interface, [`Detector`], and run in the order of [`IDENTIFIERS`] on the
//! text and on each of its normalised views. The e-mail finder and the category finders ([`FINDERS`]) run once, on
//! the text itself; the last four of them (names, organisations, quasi-identifiers, special categories) run as the
//! redactor's [`Categories`] say.
pub mod address;
pub mod birth_date;
pub mod company;
pub mod contact;
pub(crate) mod context;
pub mod device;
pub mod document;
pub mod email;
pub mod identity;
mod matches;
pub mod network;
pub mod org;
pub mod payment;
pub mod person;
pub mod phone;
pub mod quasi;
pub mod secrets;
mod spans;
pub mod special;
pub(crate) mod words;

use crate::cues::Cues;
use crate::text::Text;

pub use matches::{Match, NamePart, NamePartKind, Reason};
pub(crate) use spans::{DisjointSpans, GrowingSpans, LengthIndex, SpanIndex};

/// Which of the person finders run: names (on by default), quasi-identifiers and special categories (opt-in). The
/// organisation finder (`ORGANIZATION`) always runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Categories {
    /// `PERSON`: people's names.
    pub names: bool,
    /// `QUASI_*`: age, gender, nationality, occupation, place.
    pub quasi: bool,
    /// `SPECIAL_*`: health, religion, ethnicity, criminal record, politics, biometrics.
    pub special: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Categories { names: true, quasi: false, special: false }
    }
}

impl Categories {
    /// Whether any of the three is on.
    #[must_use]
    pub fn any(self) -> bool {
        self.names || self.quasi || self.special
    }
}

/// A finder that runs on a text (the input or one of its views) with the text's cues.
pub trait Detector: Sync {
    /// The stage name in the per-call stats and the tracing spans.
    fn name(&self) -> &'static str;

    /// The matches in `text`. `taken` holds the matches of the detectors that ran before this one.
    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match>;
}

/// The identifier detectors, in the order they run: each one sees the matches of those before it.
pub static IDENTIFIERS: &[&dyn Detector] = &[
    &identity::typed::Typed,
    &identity::contextual::Contextual,
    &phone::NationalPhones,
    &payment::iban::Ibans,
    &company::Companies,
    &payment::card::UnverifiedCards,
    &identity::labelled::Labelled,
];

/// The category finders, in the order they run on the text after the identifiers: each one sees the matches of
/// everything before it.
pub static FINDERS: &[&dyn Detector] = &[
    &birth_date::BirthDates,
    &network::IpAddresses,
    &device::Devices,
    &document::Documents,
    &secrets::Secrets,
    &contact::Contacts,
    &person::Persons,
    &org::Organizations,
    &quasi::Quasi,
    &special::Special,
];
