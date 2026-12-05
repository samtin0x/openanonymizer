//! The deterministic byte stream a surrogate is drawn from: HMAC-SHA256 blocks under the mapping's key, seeded by
//! the profile, the value's family and the value itself, one stream per attempt.
use super::SurrogateProfile;
use crate::engine::PlaceholderKey;

/// The domain label of surrogate seeds, kept apart from the keyed-placeholder digests of the same key; the profile
/// follows it, so an invalid and a valid release made with one key cannot be joined.
const SEED_LABEL: &[u8] = b"oa-surrogate/v1/";
/// The domain label of the stream blocks.
const STREAM_LABEL: &[u8] = b"oa-surrogate/v1/stream";
const SEPARATOR: &[u8] = b"\x1f";

/// The seed of a value: HMAC-SHA256(K, "oa-surrogate/v1/" ‖ profile ‖ U+001F ‖ family ‖ U+001F ‖ value), where
/// profile is the profile's former name (`strict` for invalid, `utility` for valid): the seed tag stayed when the
/// profiles were renamed, so the surrogates of a key did not change.
pub(crate) fn seed(key: &PlaceholderKey, profile: SurrogateProfile, family: &str, value: &str) -> [u8; 32] {
    let profile = profile.seed_tag().as_bytes();
    key.mac(&[SEED_LABEL, profile, SEPARATOR, family.as_bytes(), SEPARATOR, value.as_bytes()])
}

/// Bytes for one attempt at a surrogate: block `i` is HMAC-SHA256(K, label ‖ seed ‖ attempt ‖ i).
pub(crate) struct Stream<'k> {
    key: &'k PlaceholderKey,
    seed: [u8; 32],
    attempt: u32,
    block: u32,
    buf: [u8; 32],
    pos: usize,
}

impl<'k> Stream<'k> {
    pub(crate) fn new(key: &'k PlaceholderKey, seed: [u8; 32], attempt: u32) -> Stream<'k> {
        Stream { key, seed, attempt, block: 0, buf: [0; 32], pos: 32 }
    }

    /// The attempt this stream belongs to: 0 for the first try, more after a collision.
    pub(crate) fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Whether this is the last attempt before a placeholder stands in.
    pub(crate) fn is_last(&self) -> bool {
        self.attempt + 1 >= super::ATTEMPTS
    }

    /// A number below `n` fixed by the seed alone, the same in every attempt (`n` > 0).
    pub(crate) fn seed_index(&self, n: usize) -> usize {
        let v = u32::from_be_bytes([self.seed[0], self.seed[1], self.seed[2], self.seed[3]]);
        usize::try_from(v).unwrap_or(0) % n
    }

    pub(crate) fn byte(&mut self) -> u8 {
        if self.pos == self.buf.len() {
            let (a, b) = (self.attempt.to_be_bytes(), self.block.to_be_bytes());
            self.buf = self.key.mac(&[STREAM_LABEL, SEPARATOR, &self.seed, &a, &b]);
            self.block += 1;
            self.pos = 0;
        }
        self.pos += 1;
        self.buf[self.pos - 1]
    }

    /// A uniform number below `n` (`n` > 0), by rejection sampling: no modulo bias.
    pub(crate) fn below(&mut self, n: u32) -> u32 {
        let zone = u32::MAX - u32::MAX % n;
        loop {
            let v = u32::from_be_bytes([self.byte(), self.byte(), self.byte(), self.byte()]);
            if v < zone {
                return v % n;
            }
        }
    }

    /// A uniform index into a slice of `n` items (`n` > 0).
    pub(crate) fn index(&mut self, n: usize) -> usize {
        self.below(u32::try_from(n).unwrap_or(u32::MAX)) as usize
    }

    /// A uniform item of `items` (not empty).
    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.index(items.len())]
    }

    /// A random ASCII digit.
    pub(crate) fn digit(&mut self) -> char {
        char::from(b'0' + u8::try_from(self.below(10)).unwrap_or(0))
    }

    /// A random ASCII digit other than `not`.
    pub(crate) fn other_digit(&mut self, not: char) -> char {
        let d = not.to_digit(10).unwrap_or(0);
        char::from_digit((d + 1 + self.below(9)) % 10, 10).unwrap_or('0')
    }

    /// A random capital letter A-Z.
    pub(crate) fn upper(&mut self) -> char {
        char::from(b'A' + u8::try_from(self.below(26)).unwrap_or(0))
    }

    /// A random hex digit, upper case.
    pub(crate) fn hex(&mut self) -> char {
        char::from_digit(self.below(16), 16).unwrap_or('0').to_ascii_uppercase()
    }

    /// `n` random ASCII digits.
    pub(crate) fn digits(&mut self, n: usize) -> String {
        (0..n).map(|_| self.digit()).collect()
    }
}
