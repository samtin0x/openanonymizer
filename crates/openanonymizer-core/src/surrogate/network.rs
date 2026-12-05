//! IP addresses in the documentation ranges (RFC 5737, RFC 3849), locally administered MAC addresses, and IMEIs.
use super::stream::Stream;
use super::{luhn_digit, Gen, SurrogateProfile};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The IPv4 documentation networks of RFC 5737: TEST-NET-1, -2 and -3.
const TEST_NETS: [[u8; 3]; 3] = [[192, 0, 2], [198, 51, 100], [203, 0, 113]];

/// An address of the same version in a documentation range: one of 762 IPv4 hosts (neither .0 nor .255), or an
/// IPv6 address in `2001:db8::/32`.
pub(crate) fn ip(_: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    match value.parse::<IpAddr>().ok()? {
        IpAddr::V4(_) => {
            let [a, b, c] = *s.pick(&TEST_NETS);
            let host = u8::try_from(1 + s.below(254)).ok()?;
            Some(Ipv4Addr::new(a, b, c, host).to_string())
        }
        IpAddr::V6(_) => {
            let mut group = || u16::try_from(s.below(0x1_0000)).unwrap_or(0);
            let g = [group(), group(), group(), group(), group(), group()];
            Some(Ipv6Addr::new(0x2001, 0x0db8, g[0], g[1], g[2], g[3], g[4], g[5]).to_string())
        }
    }
}

/// A locally administered unicast MAC address: twelve hex digits, the first octet with the local bit set and the
/// group bit clear, so it cannot be a manufacturer's address.
pub(crate) fn mac(_: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    if value.chars().filter(char::is_ascii_hexdigit).count() != 12 {
        return None;
    }
    let first = (s.byte() & 0xFC) | 0x02;
    Some(format!("{first:02X}{}", (0..10).map(|_| s.hex()).collect::<String>()))
}

/// An IMEI (15 digits, Luhn) or IMEISV (16 digits, no check). Invalid: a random type allocation code (TAC) and a
/// failing Luhn check; valid: the TAC kept (it names a phone model, shared by many devices) and a passing check.
pub(crate) fn imei(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let valid = g.profile == SurrogateProfile::Valid && !g.unverified;
    let tac = if valid { digits.get(..8)?.to_owned() } else { s.digits(8) };
    match digits.len() {
        15 => {
            let body = format!("{tac}{}", s.digits(6));
            let check = luhn_digit(&body);
            let last = if valid { check } else { s.other_digit(check) };
            Some(format!("{body}{last}"))
        }
        16 => Some(format!("{tac}{}", s.digits(8))),
        _ => None,
    }
}
