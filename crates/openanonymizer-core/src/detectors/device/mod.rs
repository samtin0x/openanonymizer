//! Device identifiers and a person's location (IMEI, `IMEI_UNVERIFIED`, `MAC_ADDRESS`, `GEO_COORDINATES`).
//!
//! - IMEI (3GPP TS 23.003 section 6.2): TAC (8 digits) + serial number (6) + a Luhn check digit, also written
//!   without the check digit (14) or as IMEISV (16, a 2-digit software version). Masked with a label ("IMEI", the
//!   `*#06#` dial code) or a handset named on the line; a Luhn-failing value with a tight label is
//!   `IMEI_UNVERIFIED`.
//! - MAC (IEEE 802 EUI-48): six octets as `aa:bb:cc:dd:ee:ff`, `aa-bb-..` or Cisco `aabb.ccdd.eeff`, or twelve
//!   labelled hex digits. Group, all-zero, documentation (RFC 7042) and placeholder addresses, switch port tables
//!   and documentation examples stay.
//! - GEO: a decimal-degree pair (at least 2 decimals each and 6 in all), degrees-minutes-seconds, or a map share
//!   link, masked only with a person's location context (first person, tracking or sharing words, a location
//!   noun in a text about a person), never a landmark or a public place described in a guide.
//!
//! The patterns and word lists are in `rules/device.toml`.
use crate::cues::Cues;
use crate::detectors::{Detector, Match};
use crate::matching::Lexicon;
use crate::rules;
use crate::text::Text;
use std::sync::LazyLock;

mod geo;
mod imei;
mod mac;

/// A person's handset or computer named near the value.
static DEVICE_CTX: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.device_ctx"));

/// The device and location finder.
#[derive(Debug)]
pub struct Devices;

impl Detector for Devices {
    fn name(&self) -> &'static str {
        "device"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        find(text, &cues.folded, cues.strict(), taken)
    }
}

/// IMEIs, MAC addresses and coordinates in `text` (`folded` is its folded copy); `found` holds the matches of the
/// detectors that ran before. Each kind also sees the matches of the kinds before it (`prior`).
pub fn find(text: &Text, folded: &Text, strict: bool, found: &[Match]) -> Vec<Match> {
    let digits = text.chars().iter().filter(|&&c| crate::text::chars::is_digit(c)).count();
    let mut out: Vec<Match> = vec![];
    if digits >= 14 {
        out = imei::find(text, folded, strict, found);
    }
    let s = text.as_str();
    if digits >= 2 && (s.contains([':', '-', '.']) || contains_ignore_ascii_case(s, "mac")) {
        let macs = mac::find(text, folded, strict, found, &out);
        out.extend(macs);
    }
    if digits >= 6 {
        let coordinates = geo::find(text, folded, strict, found, &out);
        out.extend(coordinates);
    }
    out
}

/// Whether `s` contains `word` (ASCII), in any case.
fn contains_ignore_ascii_case(s: &str, word: &str) -> bool {
    s.as_bytes().windows(word.len()).any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
}
