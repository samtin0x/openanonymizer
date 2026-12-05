//! Replacing matches: the naming of new values (numbered, keyed or surrogate) and the random key of a mapping's
//! surrogates when the caller gives none.
use super::{apply, Mapping, Naming, Redactor, Surrogates};
use crate::detectors::Match;
use crate::error::Error;
use crate::surrogate::Replace;
use crate::text::Text;

/// Where a redactor gets random bytes: the key of surrogates made without a caller's key.
#[derive(Clone, Copy, Debug)]
pub(super) enum Random {
    /// The operating system's generator; none on `wasm32-unknown-unknown`.
    System,
    /// A function of the host that fills the buffer and says whether it could, e.g. `crypto.getRandomValues`.
    From(fn(&mut [u8]) -> bool),
}

impl Redactor {
    /// Fill `buf` with random bytes from the redactor's source; [`Error::NoRandom`] when there is none.
    fn fill_random(&self, buf: &mut [u8]) -> Result<(), Error> {
        match self.random {
            Random::From(fill) if fill(buf) => Ok(()),
            Random::From(_) => Err(Error::NoRandom),
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            Random::System => getrandom::fill(buf).map_err(|_| Error::NoRandom),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            Random::System => Err(Error::NoRandom),
        }
    }

    /// How this redactor names a value its mapping has not seen. In surrogate mode without a key, the mapping
    /// gets its random key first (fails closed: never a fixed seed).
    pub(super) fn naming(&self, mapping: &mut Mapping) -> Result<Naming<'_>, Error> {
        let length = self.placeholder_length;
        Ok(match (self.replace, self.key()) {
            (Replace::Surrogate, key) => {
                let today = self.today_now()?.ymd();
                if key.is_none() {
                    mapping.ensure_random_key(|buf| self.fill_random(buf))?;
                }
                Naming::Surrogate(Surrogates { key, length, profile: self.surrogate_profile, today })
            }
            (Replace::Keyed, Some(key)) => Naming::Keyed { key, length },
            _ => Naming::Numbered,
        })
    }

    /// The redacted text and the replacement of each match, with entries from (and added to) `mapping`.
    pub(super) fn replace_matches(
        &self,
        text: &str,
        matches: &[Match],
        mapping: &mut Mapping,
    ) -> Result<(String, Vec<String>), Error> {
        let naming = self.naming(mapping)?;
        if matches!(naming, Naming::Surrogate(_)) {
            mapping.note_originals(matches.iter().map(|m| (m.kind.as_str(), m.value.as_str())));
        }
        let t = Text::new(text);
        let ids: Vec<usize> = matches.iter().map(|m| mapping.intern(&m.kind, &m.value, naming)).collect();
        let replacements: Vec<String> =
            matches.iter().zip(&ids).map(|(m, &i)| mapping.written(i, &m.kind, t.sub(m.start, m.end))).collect();
        let mut reps: Vec<(usize, usize, &str)> =
            matches.iter().zip(&replacements).map(|(m, r)| (m.start, m.end, r.as_str())).collect();
        Ok((apply(&t, &mut reps), replacements))
    }
}
