//! IP addresses that are about a person (`IP_ADDRESS`): a user's, customer's, "my" or "your" address, a log-in or
//! access from an address, a ban, a home connection, the client of a web-server access-log line.
//!
//! Infrastructure is not masked: special-purpose ranges never are (see `address.rs`), nor a network with a prefix
//! length, a version number, or an address named by an infrastructure word or key right before it (a server, a
//! gateway, a DNS record, `host=`). Otherwise a personal word on the line decides, then an infrastructure word on the
//! line, then a personal word earlier in the paragraph. With the strict rule switches a public address with no
//! infrastructure word on its line is masked without a personal word.
mod address;

use crate::cues::Cues;
use crate::detectors::{Detector, Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use address::personal_candidate;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::LazyLock;

type LazyRx = LazyLock<Rx>;

static HAS_V4: LazyRx = rule!("network.has_v4");
static HAS_V6: LazyRx = rule!("network.has_v6");
static V4: LazyRx = rule!("network.v4");
static V6: LazyRx = rule!("network.v6");
static PREFIX: LazyRx = rule!("network.prefix");
static VERSION: LazyRx = rule!("network.version");
static INFRA_NEAR: LazyRx = rule!("network.infra_near");
static DNS_RECORD: LazyRx = rule!("network.dns_record");
static HOSTNAME_BEFORE: LazyRx = rule!("network.hostname_before");
static KEY_BEFORE: LazyRx = rule!("network.key_before");
static KEY_TOKENS: LazyRx = rule!("network.key_tokens");
static INFRA_KEY: LazyRx = rule!("network.infra_key");
static INDENTED: LazyRx = rule!("network.indented");
static PERSONAL: LazyRx = rule!("network.personal");
static PRONOUN: LazyRx = rule!("network.pronoun");
static RECORD: LazyRx = rule!("network.record");
static INFRA: LazyRx = rule!("network.infra");
static HARD_INFRA: LazyRx = rule!("network.hard_infra");
static IP_WORD: LazyRx = rule!("network.ip_word");
static MAC: LazyRx = rule!("network.mac");
static ACCESS_LOG: LazyRx = rule!("network.access_log");
static PERSONAL_KEY_TOKENS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("network.personal_key_tokens"));

/// The IP-address finder.
#[derive(Debug)]
pub struct IpAddresses;

impl Detector for IpAddresses {
    fn name(&self) -> &'static str {
        "network"
    }

    fn find(&self, text: &Text, cues: &Cues, _taken: &[Match]) -> Vec<Match> {
        find(text, cues)
    }
}

/// The `IP_ADDRESS` matches of `text`.
pub fn find(text: &Text, cues: &Cues) -> Vec<Match> {
    if text.len() < 7 {
        return vec![];
    }
    let cands = candidates(text);
    if cands.is_empty() {
        return vec![];
    }
    let f = &cues.folded;
    let mut out = vec![];
    let mut line: Option<Line> = None;
    for &(s, e) in &cands {
        // the candidates come by start, so the addresses of one line are consecutive and share its checks
        let (ls, le) = text.line_bounds(s);
        let line = match line.as_mut() {
            Some(l) if l.start == ls => l,
            _ => line.insert(Line::new(ls, le)),
        };
        if let Some(reason) = verdict(text, f, s, e, line, cues.strict()) {
            out.push(Match::new(s, e, "IP_ADDRESS", text.sub(s, e), reason));
        }
    }
    out
}

/// The spans of the public IPv4 and IPv6 addresses in `text`, by start: the addresses the context rules judge.
pub fn candidates(text: &Text) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    let count = text.len();
    if HAS_V4.find(text, 0, count).is_some() {
        for found in V4.find_all(text, 0, count) {
            let (s, e) = found.group(1).unwrap_or((found.start, found.end));
            if personal_candidate(text.sub(s, e)).is_some() {
                out.push((s, e));
            }
        }
    }
    if text.as_str().contains("::") || HAS_V6.find(text, 0, count).is_some() {
        for found in V6.find_all(text, 0, count) {
            let (s, e) = found.group(1).unwrap_or((found.start, found.end));
            let g = text.sub(s, e);
            if !plausible_v6(g) {
                continue;
            }
            let Some(a) = personal_candidate(g) else { continue };
            if (a.is_v6() || g.contains('.')) && !out.iter().any(|&(x, y)| x <= s && s < y) {
                out.push((s, e));
            }
        }
    }
    out.sort_by_key(|&(s, _)| s);
    out
}

/// An IPv6-shaped run that reads as an address rather than a time, a ratio or a list of short numbers: two colons
/// at least, a hex digit, eight groups or a `::` or an IPv4 tail, and a group of three or more digits or four
/// groups.
fn plausible_v6(g: &str) -> bool {
    if g.matches(':').count() < 2 || !g.chars().any(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let groups: Vec<&str> = g.split(':').filter(|x| !x.is_empty()).collect();
    if !g.contains("::") && groups.len() < 8 && !g.contains('.') {
        return false;
    }
    groups.iter().any(|x| x.chars().count() >= 3) || groups.len() >= 4
}

/// An address line and the checks that look at all of it (or at the lines around it), each made once for all the
/// addresses on the line, on first need.
struct Line {
    start: usize,
    end: usize,
    record: OnceCell<bool>,
    record_block: OnceCell<bool>,
    device_record: OnceCell<bool>,
    previous: OnceCell<PreviousLine>,
}

/// What the line above an address line says.
#[derive(Clone, Copy)]
struct PreviousLine {
    infra: bool,
    ip_word: bool,
    pronoun: bool,
}

impl Line {
    fn new(start: usize, end: usize) -> Self {
        Line {
            start,
            end,
            record: OnceCell::new(),
            record_block: OnceCell::new(),
            device_record: OnceCell::new(),
            previous: OnceCell::new(),
        }
    }

    /// A personal record field on the line.
    fn record(&self, f: &Text) -> bool {
        *self.record.get_or_init(|| RECORD.find(f, self.start, self.end).is_some())
    }

    fn record_block(&self, text: &Text, f: &Text) -> bool {
        *self.record_block.get_or_init(|| record_block(text, f, self.start, self.end))
    }

    fn device_record(&self, text: &Text, f: &Text) -> bool {
        *self.device_record.get_or_init(|| device_record(text, f, self.start, self.end))
    }

    /// The line above, read as a text of its own; only asked for when the line is not the first.
    fn previous(&self, text: &Text, f: &Text) -> PreviousLine {
        *self.previous.get_or_init(|| {
            let prev = detached(f, text.line_start(self.start - 1), self.start);
            PreviousLine {
                infra: INFRA.find(&prev, 0, prev.len()).is_some(),
                ip_word: IP_WORD.find(&prev, 0, prev.len()).is_some(),
                pronoun: PRONOUN.find(&prev, 0, prev.len()).is_some(),
            }
        })
    }
}

/// The first `\n\n` in `text[start..end]` (character offsets), as a character offset.
fn find_blank_line(text: &Text, start: usize, end: usize) -> Option<usize> {
    let from = text.byte(start);
    text.as_str()[from..text.byte(end)].find("\n\n").map(|b| text.char_index(from + b))
}

/// The last `\n\n` in `text[start..end]` (character offsets), as a character offset.
fn rfind_blank_line(text: &Text, start: usize, end: usize) -> Option<usize> {
    let from = text.byte(start);
    text.as_str()[from..text.byte(end)].rfind("\n\n").map(|b| text.char_index(from + b))
}

/// The characters `a..b` of `t` as a text of their own: anchors and lookbehinds see its edges, not the text
/// around it.
fn detached(t: &Text, a: usize, b: usize) -> Text {
    Text::new(t.sub(a, b))
}

/// A key whose tokens name infrastructure (`upstream_host`, `dbServer`) and none of them a person's side
/// (`client_ip`, `lastLoginIp`).
fn infra_key(key: &str) -> bool {
    let kt = Text::new(key);
    let toks: Vec<String> =
        KEY_TOKENS.find_all(&kt, 0, kt.len()).iter().map(|m| m.as_str(&kt).to_lowercase()).collect();
    if toks.iter().any(|t| PERSONAL_KEY_TOKENS.contains(t)) {
        return false;
    }
    toks.iter().any(|t| INFRA_KEY.is_full_match(t))
}

/// Some match of `rx` in the characters `a..b` of `folded` that does not overlap the address `s..e`.
fn hits_outside(rx: &Rx, folded: &Text, a: usize, b: usize, s: usize, e: usize) -> bool {
    rx.find_all(folded, a, b).iter().any(|found| !(found.start < e && found.end > s))
}

/// The address line is one `key=value` line of a block of such lines that also holds personal fields: the block
/// reaches from the blank line before it to the blank line after it, at most 600 characters each way.
fn record_block(text: &Text, f: &Text, ls: usize, le: usize) -> bool {
    let lo = ls.saturating_sub(600);
    let hi = (le + 600).min(text.len());
    let a = rfind_blank_line(text, lo, ls).unwrap_or(lo);
    // one character past `hi`, so a blank line that starts just before it is found
    let b = find_blank_line(text, le, (hi + 1).min(text.len())).unwrap_or(hi);
    RECORD.find(f, a, b).is_some() || PERSONAL.find(f, a, b).is_some()
}

/// A MAC address on the address line or the line before or after, and no infrastructure word on those lines (a
/// phone's or laptop's lease).
fn device_record(text: &Text, f: &Text, ls: usize, le: usize) -> bool {
    let a = if ls > 0 { text.line_start(ls - 1) } else { ls };
    let b = if le + 1 < text.len() { text.line_end(le + 1) } else { le };
    MAC.find(text, a, b).is_some() && HARD_INFRA.find(f, a, b).is_none()
}

/// Why the address at `s..e` is personal, or None when it is infrastructure or nothing says it is a person's.
fn verdict(text: &Text, f: &Text, s: usize, e: usize, line: &Line, strict: bool) -> Option<Reason> {
    if PREFIX.find_anchored(text, e, text.len()).is_some() {
        return None; // a network ("81.2.69.0/24"), not one host
    }
    let (ls, le) = (line.start, line.end);
    let tb_start = ls.max(s.saturating_sub(80));
    if infrastructure_before(text, f, s, ls, tb_start) {
        return None;
    }
    let tb = detached(text, tb_start, s);
    let key = KEY_BEFORE.find(&tb, 0, tb.len());
    let key_name = key.as_ref().and_then(|k| k.group(1)).map(|(a, b)| tb.sub(a, b).to_owned());
    if key_name.as_deref().is_some_and(infra_key) {
        return None;
    }
    let around = Around::new(text, s, e, ls, le);
    let ip_word = IP_WORD.find(f, around.ws, around.we).is_some();
    if let Some(reason) = around.line_evidence(text, f, (s, e), line, ip_word) {
        return Some(reason);
    }
    if let (Some(k), Some(name)) = (&key, &key_name) {
        let key_first = text.sub(ls, tb_start + k.start).trim_matches(chars::is_space).is_empty();
        if is_record_ip_field(text, f, name, key_first, line) {
            return Some(Reason::Structured); // an IP field of a record about a person ({"email": .., "reg_ip": ..})
        }
    }
    if INFRA.find(f, around.infra_ws, around.infra_we).is_some() {
        return None;
    }
    if line.device_record(text, f) {
        return Some(Reason::Context);
    }
    // a personal heading or sentence earlier in the same paragraph ("Login history", "your devices"), at most 400
    // characters back
    let lo = s.saturating_sub(400);
    let ps = if lo < ls { rfind_blank_line(text, lo, ls).unwrap_or(lo) } else { lo };
    if PERSONAL.find(f, ps, ls).is_some() && (ip_word || IP_WORD.find(f, ps, around.we).is_some()) {
        return Some(Reason::Context);
    }
    strict.then_some(Reason::Shape)
}

/// A version number, an infrastructure name or key, a DNS record or a host name right before the address at `s`.
fn infrastructure_before(text: &Text, f: &Text, s: usize, ls: usize, tb_start: usize) -> bool {
    let before = detached(f, ls.max(s.saturating_sub(40)), s);
    if VERSION.find(&before, 0, before.len()).is_some() {
        return true;
    }
    let tb = detached(text, tb_start, s);
    let host_before = detached(f, tb_start, s);
    INFRA_NEAR.find(&before, 0, before.len()).is_some()
        || DNS_RECORD.find(&tb, 0, tb.len()).is_some()
        || HOSTNAME_BEFORE.find(&host_before, 0, host_before.len()).is_some()
}

/// Whether a key named like an IP field (`reg_ip`, `last_login_ip`) holds the address in a record about a person.
fn is_record_ip_field(text: &Text, f: &Text, name: &str, key_first: bool, line: &Line) -> bool {
    let spaced = Text::new(&name.to_lowercase().replace('_', " "));
    IP_WORD.find(&spaced, 0, spaced.len()).is_some() && (line.record(f) || (key_first && line.record_block(text, f)))
}

/// The windows around an address that its evidence is looked for in.
struct Around {
    ls: usize,
    /// The address's line, up to 160 characters before and 120 after it.
    ws: usize,
    we: usize,
    /// For infrastructure words: the line from 90 characters before the address, or from the line above for an
    /// indented or list line (a YAML key: `"extra_hosts:\n  - ..."`), to 60 characters after it.
    infra_ws: usize,
    infra_we: usize,
}

impl Around {
    fn new(text: &Text, s: usize, e: usize, ls: usize, le: usize) -> Self {
        let infra_ws = if ls > 0 && INDENTED.find_anchored(text, ls, s).is_some() {
            text.line_start(ls - 1)
        } else {
            ls.max(s.saturating_sub(90))
        };
        Around { ls, ws: ls.max(s.saturating_sub(160)), we: le.min(e + 120), infra_ws, infra_we: le.min(e + 60) }
    }

    /// Evidence on the address's own line or in the question on the line above: an access-log line, a personal
    /// word, "my IP", or the answer to a request for someone's IP.
    fn line_evidence(
        &self,
        text: &Text,
        f: &Text,
        (s, e): (usize, usize),
        line: &Line,
        ip_word: bool,
    ) -> Option<Reason> {
        let ls = self.ls;
        if ls == s && ACCESS_LOG.find_anchored(text, e, text.len()).is_some() {
            return Some(Reason::Pattern); // the client of a web-server request (Common / Combined Log Format)
        }
        if hits_outside(&PERSONAL, f, self.ws, self.we, s, e) {
            return Some(Reason::Context);
        }
        if ip_word
            && hits_outside(&PRONOUN, f, self.ws, self.we, s, e)
            && HARD_INFRA.find(f, self.infra_ws, self.infra_we).is_none()
        {
            return Some(Reason::Context); // "my IP is ...", "the IP on your screen", "the router's public IP"
        }
        if ls == 0 {
            return None;
        }
        // the answer to "please send your public IP" on the line above
        let prev = line.previous(text, f);
        if prev.infra || !prev.ip_word || !prev.pronoun {
            return None;
        }
        let lead = text.sub(ls, s).trim_matches(|c| " \t-–—:•*>".contains(c));
        (lead.chars().count() <= 25).then_some(Reason::Context)
    }
}

#[cfg(test)]
mod tests;
