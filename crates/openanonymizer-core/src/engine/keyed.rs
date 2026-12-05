//! The caller's key: keyed placeholders `<TYPE_hex>`, where `hex` is the start of the HMAC-SHA256 of the type and
//! the value under the key, so the same value gets the same placeholder in every call that uses the key; and the
//! seeds of surrogates, under their own domain label.
use hmac::{KeyInit, Mac};
use std::fmt;
use std::fmt::Write as _;
use std::ops::RangeInclusive;

type HmacSha256 = hmac::Hmac<sha2::Sha256>;

/// The default number of hex digits of a keyed placeholder
/// ([`RedactorBuilder::placeholder_length`](crate::RedactorBuilder::placeholder_length)).
pub const DEFAULT_PLACEHOLDER_LENGTH: usize = 12;

/// The numbers of hex digits a keyed placeholder may be configured with.
pub const PLACEHOLDER_LENGTHS: RangeInclusive<usize> = 8..=16;

/// The byte between the type and the value in the digested message. No type contains it, so the message splits
/// back into one type and one value.
const SEPARATOR: &[u8] = b"\x1f";

/// The message of a key's fingerprint ([`PlaceholderKey::id`]).
const KEY_ID_LABEL: &[u8] = b"oa-key-id/v1";

/// The domain label of a key scoped to one release ([`PlaceholderKey::scoped`]).
const RELEASE_LABEL: &[u8] = b"oa-release/v1";

/// The fewest bytes a surrogate key may have: a shorter key can be found from the run manifest's fingerprint by
/// guessing.
pub const MIN_SURROGATE_KEY_BYTES: usize = 16;

/// A placeholder key: the HMAC-SHA256 state after absorbing the key, cloned for each digest.
#[derive(Clone)]
pub(crate) struct PlaceholderKey(HmacSha256);

impl PlaceholderKey {
    /// The key state of `key` (any length; HMAC hashes a key longer than a block).
    pub(crate) fn new(key: &[u8]) -> PlaceholderKey {
        PlaceholderKey(HmacSha256::new_from_slice(key).expect("HMAC accepts a key of any length"))
    }

    /// The lowercase hex of HMAC-SHA256(key, `kind` + U+001F + `value`): 64 digits.
    pub(crate) fn digest_hex(&self, kind: &str, value: &str) -> String {
        hex(&self.mac(&[kind.as_bytes(), SEPARATOR, value.as_bytes()]))
    }

    /// HMAC-SHA256(key, the concatenation of `parts`).
    pub(crate) fn mac(&self, parts: &[&[u8]]) -> [u8; 32] {
        let mut mac = self.0.clone();
        for p in parts {
            mac.update(p);
        }
        mac.finalize().into_bytes().into()
    }

    /// The key of one release for one recipient: HMAC-SHA256(key, "oa-release/v1" ‖ U+001F ‖ recipient ‖ U+001F ‖
    /// release), so releases made from one key cannot be joined.
    pub(crate) fn scoped(&self, recipient: &str, release: &str) -> PlaceholderKey {
        let k = self.mac(&[RELEASE_LABEL, SEPARATOR, recipient.as_bytes(), SEPARATOR, release.as_bytes()]);
        PlaceholderKey::new(&k)
    }

    /// The key's fingerprint for a run manifest: `hmac-sha256:` and the first 16 hex digits of HMAC-SHA256(key,
    /// "oa-key-id/v1"). It names the key without revealing it.
    pub(crate) fn id(&self) -> String {
        format!("hmac-sha256:{}", &hex(&self.mac(&[KEY_ID_LABEL]))[..16])
    }
}

/// The lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(2 * bytes.len()), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

impl fmt::Debug for PlaceholderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlaceholderKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_is_hmac_sha256_of_type_separator_and_value() {
        // printf 'EMAIL\x1fana@example.org' | openssl dgst -sha256 -hmac 'synthetic key'
        let key = PlaceholderKey::new(b"synthetic key");
        assert_eq!(
            key.digest_hex("EMAIL", "ana@example.org"),
            "29cd89123721aacc7c32e41f707da7d40add2d2d37f03e2ac68be373465a5cec"
        );
        assert_ne!(key.digest_hex("EMAI", "Lana@example.org"), key.digest_hex("EMAIL", "ana@example.org"));
        assert_ne!(
            PlaceholderKey::new(b"other key").digest_hex("EMAIL", "ana@example.org"),
            key.digest_hex("EMAIL", "ana@example.org")
        );
    }

    #[test]
    fn the_key_id_is_a_fingerprint_not_the_key() {
        // printf 'oa-key-id/v1' | openssl dgst -sha256 -hmac 'synthetic key'
        let id = PlaceholderKey::new(b"synthetic key").id();
        assert_eq!(id, "hmac-sha256:95a70db26e6a37c6");
        assert_ne!(id, PlaceholderKey::new(b"other key").id());
        assert!(!id.contains("synthetic"));
    }

    #[test]
    fn a_scoped_key_is_the_hmac_of_recipient_and_release() {
        // printf 'oa-release/v1\x1fclinic\x1f2026-q4' | openssl dgst -sha256 -hmac 'synthetic key'
        let key = PlaceholderKey::new(b"synthetic key");
        let scoped = key.scoped("clinic", "2026-q4");
        assert_ne!(scoped.id(), key.id());
        assert_ne!(scoped.id(), key.scoped("clinic", "2027-q1").id());
        assert_ne!(scoped.id(), key.scoped("lab", "2026-q4").id());
        assert_eq!(scoped.id(), key.scoped("clinic", "2026-q4").id());
    }

    #[test]
    fn debug_does_not_show_the_key() {
        assert_eq!(format!("{:?}", PlaceholderKey::new(b"synthetic key")), "PlaceholderKey(..)");
    }
}
