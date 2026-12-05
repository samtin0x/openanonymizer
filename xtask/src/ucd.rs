//! The Unicode 15.0 character database, read the way Python 3.12 builds its `unicodedata` (the version the
//! engine's rules and python-stdnum's tables were written against), for the character classes of Python's `str`
//! methods on one character.
//!
//! - `isalpha`: general category Lu, Ll, Lt, Lm or Lo.
//! - `isdecimal`, `isdigit`, `isnumeric`: a decimal digit, digit or numeric value in `UnicodeData.txt` (Python also
//!   takes numeric values from Unihan; those are all Han ideographs, category Lo, so none of the classes generated
//!   here depends on them, and `isnumeric` alone is not generated).
//! - `isalnum`: `isalpha`, `isdecimal`, `isdigit` or `isnumeric`.
//! - `isspace`: bidirectional class WS, B or S, or general category Zs.
//! - `isupper`, `islower`: the derived properties Uppercase and Lowercase (`DerivedCoreProperties.txt`).
use crate::fetch;
use std::collections::HashMap;

pub(crate) const VERSION: &str = "15.0.0";
const UNICODE_DATA: (&str, &str) = (
    "https://www.unicode.org/Public/15.0.0/ucd/UnicodeData.txt",
    "806e9aed65037197f1ec85e12be6e8cd870fc5608b4de0fffd990f689f376a73",
);
const DERIVED_CORE_PROPERTIES: (&str, &str) = (
    "https://www.unicode.org/Public/15.0.0/ucd/DerivedCoreProperties.txt",
    "d367290bc0867e6b484c68370530bdd1a08b6b32404601b8c7accaf83e05628d",
);
const CODE_POINTS: usize = 0x11_0000;

#[derive(Clone, Copy, Default)]
#[allow(clippy::struct_excessive_bools, reason = "independent properties of a code point")]
struct Props {
    category: [u8; 2],
    /// bidirectional class WS, B or S
    bidi_space: bool,
    decimal: bool,
    digit: bool,
    numeric: bool,
    upper: bool,
    lower: bool,
}

pub(crate) struct Ucd {
    props: Vec<Props>,
    names: HashMap<String, u32>,
}

fn code_point(hex: &str) -> Result<usize, String> {
    usize::from_str_radix(hex.trim(), 16).map_err(|e| format!("code point {hex:?}: {e}"))
}

impl Ucd {
    /// Downloads the two files of the pinned version and reads them.
    pub(crate) fn fetch() -> Result<Ucd, String> {
        let data = fetch::pinned(UNICODE_DATA.0, UNICODE_DATA.1)?;
        let derived = fetch::pinned(DERIVED_CORE_PROPERTIES.0, DERIVED_CORE_PROPERTIES.1)?;
        Ucd::parse(&data, &derived)
    }

    fn parse(unicode_data: &str, derived_core_properties: &str) -> Result<Ucd, String> {
        let mut props = vec![Props::default(); CODE_POINTS];
        let mut names = HashMap::new();
        // a range is given by its first and last entry ("<CJK Ideograph, First>"); its code points share the first
        let mut first: Option<usize> = None;
        for line in unicode_data.lines().filter(|l| !l.is_empty()) {
            let f: Vec<&str> = line.split(';').collect();
            if f.len() < 15 {
                return Err(format!("UnicodeData.txt: {line:?}"));
            }
            let cp = code_point(f[0])?;
            let category = f[2].as_bytes();
            let p = Props {
                category: [category[0], category[1]],
                bidi_space: matches!(f[4], "WS" | "B" | "S"),
                decimal: !f[6].is_empty(),
                digit: !f[7].is_empty(),
                numeric: !f[8].is_empty(),
                upper: false,
                lower: false,
            };
            let name = f[1];
            if name.ends_with(", First>") {
                first = Some(cp);
            } else if name.ends_with(", Last>") {
                let start = first.take().ok_or_else(|| format!("UnicodeData.txt: {line:?} without its First"))?;
                props[start..=cp].fill(p);
                continue;
            } else if !name.starts_with('<') {
                names.insert(name.to_owned(), u32::try_from(cp).expect("a code point fits in u32"));
            }
            props[cp] = p;
        }
        for line in derived_core_properties.lines() {
            let data = line.split('#').next().unwrap_or("");
            let Some((range, property)) = data.split_once(';') else { continue };
            let (lo, hi) = range.split_once("..").unwrap_or((range, range));
            let (lo, hi) = (code_point(lo)?, code_point(hi)?);
            match property.trim() {
                "Uppercase" => props[lo..=hi].iter_mut().for_each(|p| p.upper = true),
                "Lowercase" => props[lo..=hi].iter_mut().for_each(|p| p.lower = true),
                _ => {}
            }
        }
        Ok(Ucd { props, names })
    }

    /// The code point named `name`, as `unicodedata.lookup` finds it (character names, not aliases).
    pub(crate) fn lookup(&self, name: &str) -> Result<char, String> {
        self.names
            .get(name)
            .and_then(|&cp| char::from_u32(cp))
            .ok_or_else(|| format!("no character named {name:?} in Unicode {VERSION}"))
    }

    /// The ranges (first, last) of the code points for which `class` holds, in order.
    pub(crate) fn ranges(&self, class: Class) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut start = None;
        for (cp, p) in (0u32..).zip(&self.props) {
            match (class.holds(*p), start) {
                (true, None) => start = Some(cp),
                (false, Some(s)) => {
                    out.push((s, cp - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            out.push((s, 0x10_FFFF));
        }
        out
    }
}

/// A character class: what one of Python's `str` methods answers for one character.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Class {
    /// `str.isalnum`
    Alphanumeric,
    /// `str.isalpha`
    Alphabetic,
    /// `str.isdecimal`
    Decimal,
    /// `str.isdigit`
    Digit,
    /// `str.isspace`
    Space,
    /// `str.isupper`
    Upper,
    /// `str.islower`
    Lower,
    /// general category Lt (`str.istitle` is also true for an upper-case letter)
    Title,
}

impl Class {
    fn holds(self, p: Props) -> bool {
        let alpha = matches!(&p.category, b"Lu" | b"Ll" | b"Lt" | b"Lm" | b"Lo");
        match self {
            Class::Alphanumeric => alpha || p.decimal || p.digit || p.numeric,
            Class::Alphabetic => alpha,
            Class::Decimal => p.decimal,
            Class::Digit => p.digit,
            Class::Space => p.bidi_space || &p.category == b"Zs",
            Class::Upper => p.upper,
            Class::Lower => p.lower,
            Class::Title => &p.category == b"Lt",
        }
    }
}
