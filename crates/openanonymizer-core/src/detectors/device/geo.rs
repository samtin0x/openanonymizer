//! Coordinates of a person's location: decimal-degree pairs, degrees-minutes-seconds and map share links.
use super::DEVICE_CTX;
use crate::detectors::context::{sentence, EXAMPLE, FIRST_PERSON};
use crate::detectors::{GrowingSpans, LengthIndex, Match, Reason};
use crate::matching::{Lexicon, Rx, RxMatch};
use crate::rules;
use crate::text::chars::{is_alphanumeric, is_decimal, is_space};
use crate::text::Text;
use openanonymizer_stdnum::unicode::decimal_value;
use std::sync::LazyLock;

/// A latitude and a longitude in decimal degrees, with optional hemisphere letters.
static PAIR: LazyLock<Rx> = crate::rule!("device.pair");
/// Degrees, minutes and seconds, a hemisphere letter before or after.
static DMS: LazyLock<Rx> = crate::rule!("device.dms");
/// The host and query of a map share link (Google, Apple, OpenStreetMap, Waze, `geo:` ...).
static SHARE: LazyLock<Rx> = crate::rule!("device.share");
/// The coordinates in a share link.
static URL_PAIR: LazyLock<Rx> = crate::rule!("device.url_pair");
/// The English first-person "I" ("I'm at", "I was").
static PRONOUN_I: LazyLock<Rx> = crate::rule!("device.pronoun_i");
static LABEL_COLON_END: LazyLock<Rx> = crate::rule!("device.label_colon_end");
/// A person's location tracked or shared: GPS, a tracker, live or last location, "where are you", a pickup point.
static TRACK: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.geo_track"));
/// A location noun (position, coordinates, place, stop, scene).
static LOCATION: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.geo_loc"));
/// A landmark, a station, an institution, or "X lies at" in a guide.
static LANDMARK: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.geo_landmark"));
/// A public place a guide gives coordinates for: huts, squares, parks, lakes, beaches, viewpoints.
static PLACE: LazyLock<Lexicon> = LazyLock::new(|| rules::lexicon("device.geo_place"));

/// Matches of these types do not make a text about a person.
const NOT_PERSONAL: &str = "ADDRESS";

/// The value and the text it is judged in.
struct Candidate<'t> {
    text: &'t Text,
    folded: &'t Text,
    a: usize,
    b: usize,
}

pub(super) fn find(text: &Text, folded: &Text, strict: bool, found: &[Match], prior: &[Match]) -> Vec<Match> {
    let s = text.as_str();
    let mut out: Vec<Match> = vec![];
    if s.matches('.').count() < 2 && !s.contains('°') {
        return out;
    }
    let earlier = Earlier::new(found.iter().chain(prior));
    let mut added = GrowingSpans::default();
    let n = text.len();
    for m in SHARE.find_all(text, 0, n) {
        let Some(u) = URL_PAIR.find(text, m.end, n.min(m.end + 60)) else { continue };
        if u.start - m.end > 30 || !valid_pair(&u, text) {
            continue;
        }
        let c = Candidate { text, folded, a: m.start, b: u.end };
        if personal(&c, &earlier, strict, true) && !earlier.blocks(c.a, c.b) {
            added.insert(c.a, c.b);
            out.push(Match::new(c.a, c.b, "GEO_COORDINATES", u.as_str(text), Reason::Context));
        }
    }
    for m in PAIR.find_all(text, 0, n) {
        if !valid_pair(&m, text) {
            continue;
        }
        let group = |name| m.named(name).map_or("", |(x, y)| text.sub(x, y));
        let (sep, h1, h2) = (group("sep"), group("h1"), group("h2"));
        if sep.trim_matches(is_space).is_empty()
            && h1.trim_matches(is_space).is_empty()
            && h2.trim_matches(is_space).is_empty()
        {
            continue; // "12.50 13.75": two numbers in a row, not a pair, unless the hemispheres are written
        }
        let lng_end = m.named("lng").map_or(m.end, |(_, e)| e);
        let (a, b) = (m.start, lng_end + h2.trim_end_matches(is_space).chars().count());
        if earlier.blocks(a, b) {
            continue;
        }
        if personal(&Candidate { text, folded, a, b }, &earlier, strict, false) {
            added.insert(a, b);
            out.push(Match::new(a, b, "GEO_COORDINATES", text.sub(a, b), Reason::Context));
        }
    }
    if s.contains('°') {
        for m in DMS.find_all(text, 0, n) {
            let (a, b) = (m.start, m.end);
            if earlier.spans.overlaps(a, b) || added.overlaps(a, b) {
                continue;
            }
            if personal(&Candidate { text, folded, a, b }, &earlier, strict, false) {
                out.push(Match::new(a, b, "GEO_COORDINATES", text.sub(a, b).trim_matches(is_space), Reason::Context));
            }
        }
    }
    out
}

/// The matches of the finders that ran before, indexed for the checks on each candidate.
struct Earlier {
    spans: LengthIndex,
    /// The starts of the matches that make a record about a person (not an address), sorted.
    personal_starts: Vec<usize>,
}

impl Earlier {
    fn new<'m>(found: impl Iterator<Item = &'m Match> + Clone) -> Earlier {
        let mut personal_starts: Vec<usize> =
            found.clone().filter(|m| !m.kind.starts_with(NOT_PERSONAL)).map(|m| m.start).collect();
        personal_starts.sort_unstable();
        Earlier { spans: LengthIndex::new(found.map(|m| (m.start, m.end))), personal_starts }
    }

    /// A value overlapping a match found before that is not shorter than it. (One that only overlaps shorter
    /// matches, or this finder's own values, is kept.)
    fn blocks(&self, a: usize, b: usize) -> bool {
        self.spans.overlaps_at_least(a, b, b - a)
    }

    /// Whether a match about a person starts outside `a..b`.
    fn person_outside(&self, a: usize, b: usize) -> bool {
        let inside =
            self.personal_starts.partition_point(|&s| s < b) - self.personal_starts.partition_point(|&s| s < a);
        self.personal_starts.len() > inside
    }
}

/// A latitude in [-90, 90] and a longitude in [-180, 180], not both under 1 degree (Null Island), with at least 6
/// decimals between them (about 1 km or better).
fn valid_pair(m: &RxMatch, text: &Text) -> bool {
    let (Some(lat), Some(lng)) = (m.named("lat"), m.named("lng")) else { return false };
    let (lat, lng) = (text.sub(lat.0, lat.1), text.sub(lng.0, lng.1));
    let (Some(la), Some(lo)) = (degrees(lat), degrees(lng)) else { return false };
    if !(-90.0..=90.0).contains(&la) || !(-180.0..=180.0).contains(&lo) || (la.abs() < 1.0 && lo.abs() < 1.0) {
        return false;
    }
    let decimals = |v: &str| v.split_once('.').map_or(0, |(_, f)| f.chars().count());
    let (dl, dg) = (decimals(lat), decimals(lng));
    dl >= 2 && dg >= 2 && dl + dg >= 6
}

/// The value of a signed decimal number written with any script's digits.
fn degrees(v: &str) -> Option<f64> {
    let ascii: String = v
        .chars()
        .map(|c| match c {
            '\u{2212}' => Some('-'),
            c if is_decimal(c) => decimal_value(c).and_then(|d| char::from_digit(d, 10)),
            c => Some(c),
        })
        .collect::<Option<String>>()?;
    ascii.parse().ok()
}

fn is_letter(c: char) -> bool {
    is_alphanumeric(c) && !is_decimal(c)
}

/// The value's line; also the line before when the value opens its line ("Posisjon\n58.99, 6.06") or follows a
/// short label ending in a colon, and the line after when nothing but the value is on its line (a chat message
/// that is only a location).
fn window(t: &Text, a: usize, b: usize) -> (usize, usize) {
    // the window never reaches further than 200 characters before the value and 120 after it, so the newlines
    // are only looked for inside those bounds
    let ch = t.chars();
    let (lo, hi) = (a.saturating_sub(200), (b + 120).min(ch.len()));
    let newline = |c: &char| *c == '\n';
    let start = match ch[lo..a].iter().rposition(newline) {
        None => lo,
        Some(i) => {
            let ls = lo + i + 1;
            let labelled = a - ls <= 40 && LABEL_COLON_END.find(t, ls, a).is_some();
            if !ch[ls..a].iter().any(|&c| is_letter(c)) || labelled {
                ch[lo..ls - 1].iter().rposition(newline).map_or(lo, |j| lo + j + 1)
            } else {
                ls
            }
        }
    };
    let mut end = ch[b..hi].iter().position(newline).map_or(hi, |i| b + i);
    let has_word = ch[b..end].windows(2).any(|w| is_letter(w[0]) && is_letter(w[1]));
    if !has_word && end < hi {
        end = ch[end + 1..hi].iter().position(newline).map_or(hi, |i| end + 1 + i);
    }
    (start, end)
}

/// A first-person word or the English "I" in `pos..end`.
fn first_person(c: &Candidate<'_>, pos: usize, end: usize) -> bool {
    FIRST_PERSON.is_match_in(c.folded, pos, end) || PRONOUN_I.find(c.text, pos, end).is_some()
}

/// The leftmost landmark or, failing that, public place in `pos..end`.
fn landmark_or_place(f: &Text, pos: usize, end: usize) -> Option<RxMatch> {
    LANDMARK.find(f, pos, end).or_else(|| PLACE.find(f, pos, end))
}

/// Whether the value at `c` is a person's location. `link`: it is a map share link.
fn personal(c: &Candidate<'_>, earlier: &Earlier, strict: bool, link: bool) -> bool {
    let (a, b, f) = (c.a, c.b, c.folded);
    let (ws, we) = window(c.text, a, b);
    let (ss, se) = sentence(c.text, a, b, 200, 120, true);
    let first = first_person(c, ws, we);
    if EXAMPLE.is_match_in(f, ss, we.min(b + 80)) && !first {
        return false;
    }
    // a landmark or an institution is the subject, unless the writer puts themselves there ("I'm at the castle")
    if let Some(lm) = landmark_or_place(f, ss.max(a.saturating_sub(100)), a) {
        if !first_person(c, ws.max(lm.start.saturating_sub(40)), b) {
            return false;
        }
    }
    // the place named right after the value, unless a record about a person holds it (a last-seen point) or the
    // writer put themselves there before the value
    let others = earlier.person_outside(a, b);
    if landmark_or_place(f, b, se.min(b + 80)).is_some() && !others && !first_person(c, ws.max(a.saturating_sub(60)), a)
    {
        return false;
    }
    if first || TRACK.is_match_in(f, ws, we) {
        return true;
    }
    let location_word = LOCATION.is_match_in(f, ws, we);
    if location_word && DEVICE_CTX.is_match_in(f, ws, we) {
        return true; // "telefonens plats": a handset's position
    }
    if others && (link || location_word) {
        return true;
    }
    strict && !LANDMARK.is_match_in(f, ss, we.min(b + 60))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    fn run_with(s: &str, found: &[Match]) -> Vec<String> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        find(&t, &f, false, found, &[]).into_iter().map(|m| m.value).collect()
    }

    fn run(s: &str) -> Vec<String> {
        run_with(s, &[])
    }

    #[test]
    fn a_shared_or_tracked_position() {
        assert_eq!(run("My live location: 41.40338, 2.17403"), ["41.40338, 2.17403"]);
        assert_eq!(run("GPS tracker reported 52.52437 13.41053 N E"), ["52.52437 13.41053 N"]);
        assert_eq!(run("I'm here 48°51'24\"N 2°21'03\"E"), ["48°51'24\"N 2°21'03\"E"]);
    }

    #[test]
    fn a_share_link_is_the_location() {
        let s = "sent you my pin https://maps.google.com/?q=41.40338,2.17403 ok";
        let t = Text::new(s);
        let f = Text::from(fold(s));
        let found = find(&t, &f, false, &[], &[]);
        let spans: Vec<&str> = found.iter().map(|m| t.sub(m.start, m.end)).collect();
        // the pair inside the link is found too; the longer link wins in resolve()
        assert_eq!(spans, ["https://maps.google.com/?q=41.40338,2.17403", "41.40338,2.17403"]);
        assert_eq!(found[0].value, "41.40338,2.17403");
    }

    #[test]
    fn landmarks_guides_and_examples_stay() {
        assert!(run("The lighthouse stands at 43.36270, -8.40624 on the cape.").is_empty());
        assert!(run("Location of the museum: 50.08750, 14.42130.").is_empty());
        assert!(run("Example position: 41.40338, 2.17403").is_empty());
    }

    #[test]
    fn numbers_that_are_not_a_pair() {
        assert!(run("my values 12.50 13.75 today").is_empty(), "no separator, no hemisphere");
        assert!(run("my point 95.12345, 2.17403").is_empty(), "latitude out of range");
        assert!(run("my point 0.123456, 0.123456").is_empty(), "Null Island");
        assert!(run("my point 41.40, 2.17").is_empty(), "too few decimals");
    }

    #[test]
    fn a_location_word_needs_a_person() {
        let s = "Position: 41.40338, 2.17403";
        assert!(run(s).is_empty());
        let person = Match::new(30, 40, "EMAIL", "", Reason::Pattern);
        assert_eq!(run_with(&format!("{s} anna.x@posteo.de"), &[person]).len(), 1);
    }

    #[test]
    fn the_window_takes_the_label_line() {
        let t = Text::new("Posisjon\n58.99123, 6.06123");
        assert_eq!(window(&t, 9, 26), (0, 26));
        let t = Text::new("intro line\nPos:\n58.99123, 6.06123\nnext");
        assert_eq!(window(&t, 16, 33).0, 11);
    }
}
