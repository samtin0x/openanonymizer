//! Normalised views of a text that keep a map back to the original code-point offsets.

use crate::text::Text;
use std::collections::HashSet;

mod noise;
mod spoken;

pub use noise::{noise_view, not_grouped};
pub use spoken::spoken_view;

/// Length-preserving: other-script digits (Arabic-Indic, Persian, Devanagari, Thai, fullwidth) and fullwidth Latin
/// letters become ASCII.
pub fn ascii_digits(text: &str) -> String {
    fn map(c: char) -> char {
        let u = u32::from(c);
        // each block is contiguous: the offset from its first character picks the ASCII one
        let shift = |first: u32, ascii: u8| char::from_u32(u32::from(ascii) + (u - first)).unwrap_or(c);
        for zero in [0x0660u32, 0x06f0, 0x0966, 0x0e50, 0xff10] {
            if (zero..zero + 10).contains(&u) {
                return shift(zero, b'0');
            }
        }
        if (0xff21..0xff21 + 26).contains(&u) {
            return shift(0xff21, b'A');
        }
        if (0xff41..0xff41 + 26).contains(&u) {
            return shift(0xff41, b'a');
        }
        c
    }
    if text.is_ascii() {
        return text.to_string();
    }
    text.chars().map(map).collect()
}

#[derive(Debug)]
pub struct View {
    pub text: Text,
    pub starts: Option<Vec<usize>>,
    pub ends: Option<Vec<usize>>,
    pub changed: HashSet<usize>,
    pub regroup: HashSet<usize>,
}

impl View {
    pub fn span(&self, a: usize, b: usize) -> (usize, usize) {
        match (&self.starts, &self.ends) {
            (Some(s), Some(e)) => (s[a], e[b - 1]),
            _ => (a, b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sorted(s: &HashSet<usize>) -> Vec<usize> {
        let mut v: Vec<usize> = s.iter().copied().collect();
        v.sort_unstable();
        v
    }

    /// Every view position maps back to a non-empty, in-bounds span of the original text, in order.
    pub(super) fn assert_maps_back(v: &View, original: &Text) {
        let (s, e) = (v.starts.as_ref().unwrap(), v.ends.as_ref().unwrap());
        assert_eq!(s.len(), v.text.len());
        assert_eq!(e.len(), v.text.len());
        for i in 0..v.text.len() {
            assert!(s[i] <= e[i] && e[i] <= original.len(), "position {i}: {}..{}", s[i], e[i]);
            if i > 0 {
                assert!(s[i - 1] <= s[i], "starts must not decrease at {i}");
            }
        }
    }

    #[test]
    fn ascii_digits_maps_other_scripts_and_keeps_the_length() {
        let cases = [
            ("\u{660}\u{661}\u{662}\u{663}\u{664}\u{665}\u{666}\u{667}\u{668}\u{669}", "0123456789"), // Arabic-Indic
            ("\u{6f0}\u{6f9}", "09"),                                                                 // Persian
            ("\u{966}\u{96f}", "09"),                                                                 // Devanagari
            ("\u{e50}\u{e59}", "09"),                                                                 // Thai
            ("\u{ff10}\u{ff19}", "09"),                     // fullwidth digits
            ("\u{ff21}\u{ff3a}\u{ff41}\u{ff5a}", "AZaz"),   // fullwidth letters
            ("caf\u{e9} \u{1f600}", "caf\u{e9} \u{1f600}"), // anything else
            ("plain ascii 123", "plain ascii 123"),
        ];
        for (input, want) in cases {
            let got = ascii_digits(input);
            assert_eq!(got, want, "{input:?}");
            assert_eq!(got.chars().count(), input.chars().count(), "{input:?}: length changed");
        }
    }
}
