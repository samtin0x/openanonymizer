//! MAC addresses (EUI-48): six separated octets, Cisco dotted groups, or twelve labelled hex digits.
use super::DEVICE_CTX;
use crate::detectors::context::{sentence, EXAMPLE, FIRST_PERSON};
use crate::detectors::{LengthIndex, Match, Reason};
use crate::matching::{Lexicon, Rx};
use crate::rules;
use crate::text::Text;
use std::sync::LazyLock;

/// `aa:bb:cc:dd:ee:ff`, `aa-bb-cc-dd-ee-ff`, `aabb.ccdd.eeff`.
static SEPARATED: LazyLock<Rx> = crate::rule!("device.mac");
/// Twelve hex digits with at least one letter and one digit.
static COMPACT: LazyLock<Rx> = crate::rule!("device.mac_compact");
/// A word that makes twelve bare hex digits worth reading as a MAC address.
static HINT: LazyLock<Rx> = crate::rule!("device.mac_hint");
static LABEL: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.mac_label"));
/// Network infrastructure: a switch's port table, a neighbour on an uplink, sensors and beacons.
static INFRA: LazyLock<Rx> = LazyLock::new(|| rules::alternation("device.infra"));

pub(super) fn find(text: &Text, folded: &Text, strict: bool, found: &[Match], prior: &[Match]) -> Vec<Match> {
    let n = text.len();
    let mut spans: Vec<(usize, usize, bool)> =
        SEPARATED.find_all(text, 0, n).iter().map(|m| (m.start, m.end, true)).collect();
    if text.as_str().contains(|c: char| c.is_ascii_digit()) && HINT.is_match(text) {
        spans.extend(COMPACT.find_all(text, 0, n).iter().map(|m| (m.start, m.end, false)));
    }
    let earlier = LengthIndex::new(found.iter().chain(prior).map(|m| (m.start, m.end)));
    let mut out = vec![];
    for (a, b, separated) in spans {
        let hex: String = text.slice(a, b).iter().filter(|c| c.is_ascii_hexdigit()).collect();
        if is_placeholder(octets(&hex)) {
            continue;
        }
        let labelled = LABEL.is_match_in(folded, a.saturating_sub(60), a);
        if !separated && !labelled {
            continue; // twelve bare hex digits are a hash or a key unless labelled
        }
        let all_digits = hex.chars().all(|c| c.is_ascii_digit());
        if all_digits
            && text.sub(a, b).contains('-')
            && !labelled
            && !DEVICE_CTX.is_match_in(folded, a.saturating_sub(40), a)
        {
            continue; // "37-52-18-64-09-21": six pairs of digits are as often a number dictated in pairs
        }
        let (s, e) = sentence(text, a, b, 160, 80, true);
        if EXAMPLE.is_match_in(folded, s, e) {
            continue;
        }
        let infra = !INFRA.find_all(folded, s.max(a.saturating_sub(60)), e.min(b + 40)).is_empty();
        if infra && !FIRST_PERSON.is_match_in(folded, s, e) && !strict {
            continue; // a switch port table: infrastructure, not a person's device
        }
        if earlier.overlaps_at_least(a, b, b - a) {
            continue;
        }
        let reason = if separated { Reason::Pattern } else { Reason::Context };
        out.push(Match::new(a, b, "MAC_ADDRESS", hex.to_ascii_uppercase(), reason));
    }
    out
}

fn octets(hex: &str) -> [u8; 6] {
    let mut o = [0u8; 6];
    for (k, slot) in o.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).unwrap_or_default();
    }
    o
}

/// Not one interface: a group address (broadcast, multicast), all zeros, the RFC 7042 documentation range, mostly
/// zero octets, or a placeholder (`aa:bb:cc:..`, `12:34:56:78:9a:bc`).
fn is_placeholder(o: [u8; 6]) -> bool {
    if o[0] & 1 == 1 {
        return true;
    }
    if o.iter().all(|&x| x == 0) || o[..5] == [0x00, 0x00, 0x5E, 0x00, 0x53] {
        return true;
    }
    #[allow(clippy::naive_bytecount, reason = "six octets: a dependency would not pay for itself")]
    let zero_octets = o.iter().filter(|&&x| x == 0).count();
    if zero_octets >= 3 {
        return true; // mostly zero octets, such as the hidden MAC Android reports (02 and five zero octets)
    }
    if o[..3].iter().all(|&x| x >> 4 == x & 15) {
        return true;
    }
    let step = i16::from(o[1]) - i16::from(o[0]);
    o.windows(2).all(|w| i16::from(w[1]) - i16::from(w[0]) == step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    fn run(s: &str) -> Vec<(String, Reason)> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        find(&t, &f, false, &[], &[]).into_iter().map(|m| (m.value, m.reason)).collect()
    }

    #[test]
    fn separated_octets_in_every_notation() {
        for s in ["3c:a6:f6:21:9b:0e", "3C-A6-F6-21-9B-0E", "3ca6.f621.9b0e"] {
            assert_eq!(run(&format!("my laptop's address is {s} now")), [("3CA6F6219B0E".to_owned(), Reason::Pattern)]);
        }
    }

    #[test]
    fn bare_hex_needs_a_label() {
        assert_eq!(run("MAC address: 3ca6f6219b0e"), [("3CA6F6219B0E".to_owned(), Reason::Context)]);
        assert!(run("hash 3ca6f6219b0e on the mac").is_empty(), "the label must come before");
        assert!(run("commit 3ca6f6219b0e").is_empty());
    }

    #[test]
    fn placeholders_and_group_addresses_stay() {
        for s in [
            "ff:ff:ff:ff:ff:ff",
            "01:00:5e:7f:00:01",
            "00:00:5e:00:53:2a",
            "02:00:00:00:00:07",
            "aa:bb:cc:21:9b:0e",
            "12:34:56:78:9a:bc",
        ] {
            assert!(run(&format!("my MAC {s}")).is_empty(), "{s}");
        }
    }

    #[test]
    fn digit_pairs_with_dashes_need_a_label() {
        assert!(run("call 37-52-18-64-09-21 today").is_empty());
        assert_eq!(run("MAC 36-52-18-64-09-21").len(), 1);
    }

    #[test]
    fn infrastructure_and_examples_stay() {
        assert!(run("switch port Gi1/0/12 learned 3c:a6:f6:21:9b:0e").is_empty());
        assert_eq!(run("my laptop on switch port 4 is 3c:a6:f6:21:9b:0e").len(), 1, "first person keeps it");
        assert!(run("Example: 3c:a6:f6:21:9b:0e").is_empty());
    }
}
