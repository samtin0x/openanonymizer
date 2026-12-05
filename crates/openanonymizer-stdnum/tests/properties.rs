//! Property tests: values built by an independent implementation of each scheme's check-digit algorithm must
//! validate, and changing any one character to another of its class (a digit for a digit, a check letter for
//! another) must not, for schemes whose check digit detects every single substitution.
//!
//! The generators below are written from the published algorithms, not from this crate's code, so a mismatch
//! points at one of the two (`tests/parity.rs` compares the crate itself with python-stdnum).
use openanonymizer_stdnum::{Scheme, FALLBACK_TODAY};
use proptest::prelude::*;

/// `stdnum.<scheme>.is_valid(s)`, by python-stdnum name.
fn is_valid(scheme: &str, s: &str) -> bool {
    scheme.parse::<Scheme>().unwrap_or_else(|_| panic!("unknown scheme {scheme}")).is_valid(s)
}

// ---- independent generators ----------------------------------------------------------------------------------

fn digits(n: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0u8..10, n).prop_map(|v| v.into_iter().map(|d| char::from(b'0' + d)).collect())
}

fn d(c: char) -> u32 {
    c.to_digit(10).unwrap()
}

/// Append the Luhn check digit.
fn luhn_complete(body: &str) -> String {
    let s: u32 = body
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let x = d(c);
            if i % 2 == 0 {
                let y = 2 * x;
                if y > 9 {
                    y - 9
                } else {
                    y
                }
            } else {
                x
            }
        })
        .sum();
    format!("{body}{}", (10 - s % 10) % 10)
}

const DNI_LETTERS: &[u8; 23] = b"TRWAGMYFPDXBNJZSQVHLCKE";

fn make_dni(n: u32) -> String {
    format!("{n:08}{}", char::from(DNI_LETTERS[(n % 23) as usize]))
}

fn make_nie(prefix: usize, n: u32) -> String {
    let full = u32::try_from(prefix).unwrap() * 10_000_000 + n;
    format!("{}{n:07}{}", ['X', 'Y', 'Z'][prefix], char::from(DNI_LETTERS[(full % 23) as usize]))
}

/// ISO 13616: two check digits making `bban + country + checks` = 1 mod 97.
fn make_iban(country: &str, bban: &str) -> String {
    let moved = format!("{bban}{country}00");
    let mut r: u64 = 0;
    for c in moved.chars() {
        let v = u64::from(c.to_digit(36).unwrap());
        r = if v < 10 { (r * 10 + v) % 97 } else { (r * 100 + v) % 97 };
    }
    format!("{country}{:02}{bban}", 98 - r)
}

/// Dutch BSN: the "11-test" with weights 9..2 and -1; None when no last digit fits.
fn make_bsn(body: &str) -> Option<String> {
    let s: i64 = body.chars().zip((2..=9).rev()).map(|(c, w)| i64::from(d(c)) * w).sum();
    (0..10).find(|&last| (s - last) % 11 == 0).map(|last| format!("{body}{last}"))
}

/// Polish PESEL: YYMMDD (1900s month encoding) + 4 digits + check (weights 1,3,7,9).
fn make_pesel(yy: u32, mm: u32, dd: u32, serial: &str) -> String {
    let body = format!("{yy:02}{mm:02}{dd:02}{serial}");
    let w = [1, 3, 7, 9, 1, 3, 7, 9, 1, 3];
    let s: u32 = body.chars().zip(w).map(|(c, w)| d(c) * w).sum();
    format!("{body}{}", (10 - s % 10) % 10)
}

/// EAN-13: weights 1,3 from the left; check makes the sum a multiple of 10.
fn make_ean13(body: &str) -> String {
    let s: u32 = body.chars().enumerate().map(|(i, c)| d(c) * if i % 2 == 0 { 1 } else { 3 }).sum();
    format!("{body}{}", (10 - s % 10) % 10)
}

/// French NIR: 13 digits + 97 - (n mod 97).
fn make_nir(body: &str) -> String {
    let n: u64 = body.parse().unwrap();
    format!("{body}{:02}", 97 - n % 97)
}

/// Verhoeff's multiplication table: the dihedral group D5 (rotations 0-4, reflections 5-9).
fn verhoeff_d(j: usize, k: usize) -> usize {
    match (j < 5, k < 5) {
        (true, true) => (j + k) % 5,
        (true, false) => (j + k - 5) % 5 + 5,
        (false, true) => (j - k) % 5 + 5,
        (false, false) => (j + 5 - k) % 5,
    }
}

/// Verhoeff's permutation for position `i`: the base permutation applied `i % 8` times.
fn verhoeff_p(i: usize, x: usize) -> usize {
    const BASE: [usize; 10] = [1, 5, 7, 6, 2, 8, 3, 0, 9, 4];
    (0..i % 8).fold(x, |x, _| BASE[x])
}

/// The inverse of `j` in D5.
fn verhoeff_inv(j: usize) -> usize {
    (0..10).find(|&k| verhoeff_d(j, k) == 0).unwrap()
}

/// Append the Verhoeff check digit.
fn verhoeff_complete(body: &str) -> String {
    let mut c = 0;
    for (i, ch) in body.chars().rev().enumerate() {
        c = verhoeff_d(c, verhoeff_p(i + 1, d(ch) as usize));
    }
    format!("{body}{}", verhoeff_inv(c))
}

/// Every value obtained by replacing one ASCII digit of `s` with another digit.
fn digit_twins(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = vec![];
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_digit() {
            continue;
        }
        for r in '0'..='9' {
            if r != c {
                let mut t = chars.clone();
                t[i] = r;
                out.push(t.into_iter().collect());
            }
        }
    }
    out
}

/// Every value obtained by replacing the last character (a check letter) with another letter of `alphabet`.
fn letter_twins(s: &str, alphabet: &[u8]) -> Vec<String> {
    let (head, last) = s.split_at(s.len() - 1);
    alphabet.iter().map(|&b| char::from(b)).filter(|c| c.to_string() != last).map(|c| format!("{head}{c}")).collect()
}

fn assert_valid_and_twins_invalid(scheme: &str, v: &str, twins: Vec<String>) -> Result<(), TestCaseError> {
    prop_assert!(is_valid(scheme, v), "{scheme}: generated {v:?} must be valid");
    for t in twins {
        prop_assert!(!is_valid(scheme, &t), "{scheme}: single-character twin {t:?} of {v:?} must be invalid");
    }
    Ok(())
}

// ---- properties -----------------------------------------------------------------------------------------------

proptest! {
    #[test]
    fn luhn(body in (12usize..19).prop_flat_map(digits)) {
        let v = luhn_complete(&body);
        assert_valid_and_twins_invalid("luhn", &v, digit_twins(&v))?;
    }

    #[test]
    fn es_dni(n in 0u32..100_000_000) {
        let v = make_dni(n);
        let mut twins = digit_twins(&v);
        twins.extend(letter_twins(&v, DNI_LETTERS));
        assert_valid_and_twins_invalid("es.dni", &v, twins)?;
        prop_assert!(is_valid("es.nif", &v), "a DNI is a NIF");
        // compact() removes separators
        let dashed = format!("{}-{}", &v[..8], &v[8..]);
        prop_assert!(is_valid("es.dni", &dashed), "{}", dashed);
    }

    #[test]
    fn es_nie(prefix in 0usize..3, n in 0u32..10_000_000) {
        let v = make_nie(prefix, n);
        let mut twins = digit_twins(&v);
        twins.extend(letter_twins(&v, DNI_LETTERS));
        assert_valid_and_twins_invalid("es.nie", &v, twins)?;
    }

    #[test]
    fn iban_de(bban in digits(18)) {
        let v = make_iban("DE", &bban);
        assert_valid_and_twins_invalid("iban", &v, digit_twins(&v))?;
        // printed in groups of four, and in lower case
        let grouped: Vec<String> = v.as_bytes().chunks(4).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
        let spaced = grouped.join(" ");
        prop_assert!(is_valid("iban", &spaced), "{}", spaced);
        prop_assert!(is_valid("iban", &v.to_lowercase()));
    }

    #[test]
    fn iban_nl(bank in "[A-Z]{4}", account in digits(10)) {
        let v = make_iban("NL", &format!("{bank}{account}"));
        assert_valid_and_twins_invalid("iban", &v, digit_twins(&v))?;
    }

    #[test]
    fn nl_bsn(body in digits(8)) {
        // at most one body in eleven has no valid last digit
        if let Some(v) = make_bsn(&body) {
            if v.bytes().any(|b| b != b'0') {
                assert_valid_and_twins_invalid("nl.bsn", &v, digit_twins(&v))?;
            }
        }
    }

    #[test]
    fn pl_pesel(yy in 0u32..100, mm in 1u32..13, dd in 1u32..29, serial in digits(4)) {
        let v = make_pesel(yy, mm, dd, &serial);
        assert_valid_and_twins_invalid("pl.pesel", &v, digit_twins(&v))?;
        let birth = Scheme::PlPesel.birth_date_on(&v, FALLBACK_TODAY);
        prop_assert_eq!(birth, Some((1900 + i32::try_from(yy).unwrap(), mm, dd)));
    }

    #[test]
    fn ean_13(body in digits(12)) {
        let v = make_ean13(&body);
        assert_valid_and_twins_invalid("ean", &v, digit_twins(&v))?;
    }

    #[test]
    fn fr_nir(sex in 1u32..3, rest in digits(12)) {
        let v = make_nir(&format!("{sex}{rest}"));
        assert_valid_and_twins_invalid("fr.nir", &v, digit_twins(&v))?;
    }

    #[test]
    fn in_aadhaar(first in 2u32..10, rest in digits(10)) {
        let v = verhoeff_complete(&format!("{first}{rest}"));
        let palindrome = v.chars().eq(v.chars().rev());
        prop_assume!(!palindrome);
        assert_valid_and_twins_invalid("in_.aadhaar", &v, digit_twins(&v))?;
    }

    /// No scheme panics or accepts garbage of the wrong alphabet, whatever the input.
    #[test]
    fn arbitrary_input_never_panics(s in "\\PC{0,40}") {
        for scheme in Scheme::ALL {
            let _ = scheme.is_valid_on(&s, (2026, 1, 15));
        }
    }

    #[test]
    fn letters_only_are_never_a_numeric_id(s in "[a-z]{6,20}") {
        for scheme in ["luhn", "nl.bsn", "pl.pesel", "fr.nir", "in_.aadhaar", "ean", "es.dni"] {
            prop_assert!(!is_valid(scheme, &s), "{scheme} accepted {s:?}");
        }
    }
}

#[test]
fn generators_reproduce_known_check_digits() {
    // hand-checked once against python-stdnum 2.2 (synthetic values)
    assert_eq!(make_dni(48_213_067), "48213067F");
    assert_eq!(make_nie(1, 3_150_792), "Y3150792J");
    assert_eq!(make_iban("DE", "370205000009738546"), "DE43370205000009738546");
    assert_eq!(luhn_complete("491773205146128"), "4917732051461285");
    assert_eq!(make_bsn("31876452").as_deref(), Some("318764520"));
    assert_eq!(make_pesel(87, 2, 14, "0368"), "87021403683");
}
