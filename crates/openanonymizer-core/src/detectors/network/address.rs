//! IP address text forms and the special-purpose ranges that never identify a person.
//!
//! IPv4 is the dotted quad of RFC 791 (four decimal octets, no leading zeros). IPv6 accepts every text form of
//! RFC 4291 section 2.2: eight hextets, one `::` for a run of zero hextets, and an IPv4 tail in the last 32 bits.
use crate::rules;
use std::sync::LazyLock;

/// A parsed address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IpAddr {
    V4(u32),
    V6(u128),
}

impl IpAddr {
    /// The IPv4 address an IPv4-mapped IPv6 address (`::ffff:a.b.c.d`) stands for, else the address itself.
    fn unmapped(self) -> IpAddr {
        match self {
            IpAddr::V6(v) if v >> 32 == 0xffff => IpAddr::V4(u32::try_from(v & 0xffff_ffff).expect("32 bits")),
            a => a,
        }
    }

    pub(super) fn is_v6(self) -> bool {
        matches!(self, IpAddr::V6(_))
    }
}

/// A network: an address and its prefix length.
#[derive(Clone, Copy, Debug)]
struct Network {
    base: IpAddr,
    prefix: u32,
}

impl Network {
    fn parse(s: &str) -> Option<Network> {
        let (addr, len) = s.split_once('/')?;
        Some(Network { base: parse(addr)?, prefix: len.parse().ok()? })
    }

    fn contains(&self, a: IpAddr) -> bool {
        let same_prefix = |x: u128, y: u128, bits: u32| {
            let shift = bits - self.prefix.min(bits);
            x.checked_shr(shift).unwrap_or(0) == y.checked_shr(shift).unwrap_or(0)
        };
        match (self.base, a) {
            (IpAddr::V4(n), IpAddr::V4(x)) => same_prefix(u128::from(n), u128::from(x), 32),
            (IpAddr::V6(n), IpAddr::V6(x)) => same_prefix(n, x, 128),
            _ => false,
        }
    }
}

static SPECIAL: LazyLock<Vec<Network>> = LazyLock::new(|| {
    rules::words::<Vec<String>>("network.special_networks")
        .iter()
        .map(|n| Network::parse(n).unwrap_or_else(|| panic!("network.special_networks: bad network {n}")))
        .collect()
});

/// The address a candidate spells, unless it is malformed or special-purpose (private, loopback, link-local,
/// documentation, multicast, reserved...). Defanged dots (`[.]`, `(.)`) and full-width dots count as dots, and a
/// zone index (`%eth0`) is ignored. An IPv4-mapped IPv6 address is returned as its IPv4 address.
pub(super) fn personal_candidate(s: &str) -> Option<IpAddr> {
    let s = s.replace("[.]", ".").replace("(.)", ".").replace('．', ".");
    let a = parse(s.split('%').next().unwrap_or_default())?.unmapped();
    (!SPECIAL.iter().any(|n| n.contains(a))).then_some(a)
}

/// An IPv4 or IPv6 address in text form.
fn parse(s: &str) -> Option<IpAddr> {
    parse_v4(s).map(IpAddr::V4).or_else(|| parse_v6(s).map(IpAddr::V6))
}

fn parse_v4(s: &str) -> Option<u32> {
    let octets: Vec<&str> = s.split('.').collect();
    if octets.len() != 4 {
        return None;
    }
    octets.iter().try_fold(0u32, |acc, o| Some((acc << 8) | u32::from(parse_octet(o)?)))
}

fn parse_octet(o: &str) -> Option<u8> {
    if o.is_empty() || o.len() > 3 || !o.bytes().all(|b| b.is_ascii_digit()) || (o.len() > 1 && o.starts_with('0')) {
        return None;
    }
    o.parse().ok()
}

fn parse_hextet(h: &str) -> Option<u128> {
    if h.is_empty() || h.len() > 4 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(h, 16).ok()
}

const HEXTETS: usize = 8;

fn parse_v6(s: &str) -> Option<u128> {
    let mut parts: Vec<String> = s.split(':').map(str::to_owned).collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|p| p.contains('.')) {
        let v4 = parse_v4(&parts.pop()?)?;
        parts.push(format!("{:x}", v4 >> 16));
        parts.push(format!("{:x}", v4 & 0xffff));
    }
    if parts.len() > HEXTETS + 1 {
        return None;
    }
    let n = parts.len();
    // the one empty part between the first and the last is the `::`
    let mut skip = None;
    for (i, p) in parts.iter().enumerate().take(n - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return None;
            }
            skip = Some(i);
        }
    }
    let (hi, lo, skipped) = match skip {
        Some(i) => {
            let mut hi = i;
            let mut lo = n - i - 1;
            if parts[0].is_empty() {
                hi -= 1;
                if hi != 0 {
                    return None; // a leading ':' that is not '::'
                }
            }
            if parts[n - 1].is_empty() {
                lo -= 1;
                if lo != 0 {
                    return None; // a trailing ':' that is not '::'
                }
            }
            let skipped = HEXTETS.checked_sub(hi + lo).filter(|&k| k >= 1)?;
            (hi, lo, skipped)
        }
        None => {
            if n != HEXTETS || parts[0].is_empty() || parts[n - 1].is_empty() {
                return None;
            }
            (n, 0, 0)
        }
    };
    let mut v: u128 = 0;
    for p in &parts[..hi] {
        v = (v << 16) | parse_hextet(p)?;
    }
    v = u32::try_from(16 * skipped).ok().and_then(|bits| v.checked_shl(bits)).unwrap_or(0);
    for p in &parts[n - lo..] {
        v = (v << 16) | parse_hextet(p)?;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_needs_four_plain_decimal_octets() {
        assert_eq!(parse_v4("81.2.69.160"), Some(0x5102_45a0));
        assert_eq!(parse_v4("255.255.255.255"), Some(u32::MAX));
        for bad in ["81.2.69", "81.2.69.160.1", "81.02.69.160", "81.2.69.256", "81.2.69.", "8a.2.69.160", "٨١.2.69.160"]
        {
            assert_eq!(parse_v4(bad), None, "{bad}");
        }
    }

    #[test]
    fn ipv6_accepts_every_rfc_4291_text_form() {
        assert_eq!(parse_v6("2a02:1810:4d02:5c00:1:2:3:4"), Some(0x2a02_1810_4d02_5c00_0001_0002_0003_0004));
        assert_eq!(parse_v6("2a02:1810::4"), Some(0x2a02_1810_0000_0000_0000_0000_0000_0004));
        assert_eq!(parse_v6("::"), Some(0));
        assert_eq!(parse_v6("::1"), Some(1));
        assert_eq!(parse_v6("1:2:3:4:5:6:7::"), Some(0x0001_0002_0003_0004_0005_0006_0007_0000));
        assert_eq!(parse_v6("::ffff:81.2.69.160"), Some(0xffff_5102_45a0));
        assert_eq!(parse_v6("2a02::81.2.69.160"), Some(0x2a02_0000_0000_0000_0000_0000_5102_45a0));
    }

    #[test]
    fn ipv6_rejects_malformed_forms() {
        for bad in [
            "1::2::3",
            ":1:2:3:4:5:6:7",
            "1:2:3:4:5:6:7:",
            "1:2:3:4:5:6:7",
            "1:2:3:4:5:6:7:8:9",
            "1:2:3:4:5:6:7:8::",
            "12345::1",
            "g::1",
            "1:",
            "::81.2.69.256",
            "1:2:3:4:5:6:7::81.2.69.160",
        ] {
            assert_eq!(parse_v6(bad), None, "{bad}");
        }
    }

    #[test]
    fn special_purpose_ranges_are_not_personal() {
        for special in [
            "10.4.0.12",
            "172.20.1.1",
            "192.168.1.20",
            "100.64.3.3",
            "127.0.0.1",
            "169.254.9.9",
            "192.0.2.15",
            "198.51.100.7",
            "203.0.113.200",
            "224.0.0.251",
            "250.1.1.1",
            "0.1.2.3",
            "198.19.255.1",
            "::1",
            "::",
            "2001:db8::42",
            "3fff:0fff::1",
            "fd12:3456::1",
            "fe80::1%eth0",
            "fec0::9",
            "ff02::fb",
            "100::7",
            "::ffff:10.0.0.1",
        ] {
            assert_eq!(personal_candidate(special), None, "{special}");
        }
    }

    #[test]
    fn public_and_unallocated_addresses_are_candidates() {
        assert_eq!(personal_candidate("81.2.69.160"), Some(IpAddr::V4(0x5102_45a0)));
        assert_eq!(personal_candidate("81[.]2(.)69．160"), Some(IpAddr::V4(0x5102_45a0)));
        assert_eq!(personal_candidate("::ffff:81.2.69.160"), Some(IpAddr::V4(0x5102_45a0)));
        assert!(personal_candidate("2a02:1810:4d02:5c00::1").is_some_and(IpAddr::is_v6));
        assert!(personal_candidate("4000::1").is_some(), "outside 2000::/3 is not special-purpose");
        assert!(personal_candidate("3fff:1000::1").is_some(), "just past 3fff::/20");
        assert_eq!(personal_candidate("81.2.69"), None);
    }
}
