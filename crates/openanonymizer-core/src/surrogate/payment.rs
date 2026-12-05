//! IBANs and payment cards.
//!
//! An IBAN keeps its country and length; its account part is drawn again (a random bank code), and its check
//! digits are wrong (invalid) or right, national checks included (valid). A card keeps its brand and length: invalid
//! takes a processor's documented test number of that brand and length first, then a number failing the Luhn check;
//! valid a Luhn-valid number of the brand.
use super::stream::Stream;
use super::{luhn_digit, Gen, SurrogateProfile};
use openanonymizer_stdnum::Scheme;

/// Draws before giving up on a valid IBAN (national check digits pass about one draw in a hundred).
const DRAWS: usize = 2000;

/// A card brand: its issuer ranges as (low, high, digits of the prefix).
struct Brand {
    ranges: &'static [(u32, u32, usize)],
}

/// The card brands, most specific ranges first: Visa, Mastercard, American Express, Discover, Diners Club, JCB,
/// `UnionPay`, Maestro and Mir.
static BRANDS: &[Brand] = &[
    Brand { ranges: &[(4, 4, 1)] },
    Brand { ranges: &[(51, 55, 2), (2221, 2720, 4)] },
    Brand { ranges: &[(34, 34, 2), (37, 37, 2)] },
    Brand { ranges: &[(6011, 6011, 4), (644, 649, 3), (65, 65, 2)] },
    Brand { ranges: &[(300, 305, 3), (36, 36, 2), (38, 39, 2)] },
    Brand { ranges: &[(3528, 3589, 4)] },
    Brand { ranges: &[(62, 62, 2)] },
    Brand { ranges: &[(50, 50, 2), (56, 58, 2), (6304, 6304, 4), (6759, 6759, 4), (6761, 6763, 4)] },
    Brand { ranges: &[(2200, 2204, 4)] },
];

/// Test card numbers documented by a payment processor (Stripe's testing page): they never charge a real account.
pub(crate) static TEST_CARDS: &[&str] = &[
    "4242424242424242",
    "4000056655665556",
    "5555555555554444",
    "2223003122003222",
    "5200828282828210",
    "5105105105105100",
    "378282246310005",
    "371449635398431",
    "6011111111111117",
    "6011000990139424",
    "3056930009020004",
    "36227206271667",
    "3566002020360505",
    "6200000000000005",
    "6205500000000000004",
];

/// The index of the brand of card number `digits` in [`BRANDS`].
pub(crate) fn brand(digits: &str) -> Option<usize> {
    BRANDS.iter().position(|b| {
        b.ranges
            .iter()
            .any(|&(lo, hi, n)| digits.get(..n).and_then(|p| p.parse().ok()).is_some_and(|p| (lo..=hi).contains(&p)))
    })
}

/// A card surrogate of the same length and brand as `value`. A card of no known brand keeps its first digit and
/// lands in no known brand's range either.
pub(crate) fn card(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let len = digits.len();
    if len < 2 {
        return None;
    }
    let brand = brand(&digits);
    let valid = g.profile == SurrogateProfile::Valid && !g.unverified;
    if !valid && !g.unverified {
        let pool: Vec<&str> =
            TEST_CARDS.iter().copied().filter(|c| c.len() == len && self::brand(c) == brand).collect();
        let attempt = s.attempt() as usize;
        if attempt < pool.len() {
            return Some(pool[(s.seed_index(pool.len()) + attempt) % pool.len()].to_owned());
        }
    }
    let body = match brand {
        Some(index) => {
            let &(lo, hi, width) = s.pick(BRANDS[index].ranges);
            let prefix = format!("{:0width$}", lo + s.below(hi - lo + 1));
            format!("{prefix}{}", s.digits(len.checked_sub(1 + prefix.len())?))
        }
        None => {
            (0..DRAWS).map(|_| format!("{}{}", &digits[..1], s.digits(len - 2))).find(|b| self::brand(b).is_none())?
        }
    };
    let check = luhn_digit(&body);
    let last = if valid { check } else { s.other_digit(check) };
    Some(format!("{body}{last}"))
}

/// The value of a letter or digit in the IBAN check (A = 10 ... Z = 35).
fn iban_value(c: char) -> u32 {
    c.to_digit(36).unwrap_or(0)
}

/// The IBAN check digits of `country` and `bban`: 98 minus (BBAN, country, "00") mod 97.
fn check_digits(country: &str, bban: &str) -> u32 {
    let rem = bban.chars().chain(country.chars()).chain("00".chars()).fold(0u32, |r, c| {
        let v = iban_value(c);
        (if v >= 10 { r * 100 + v } else { r * 10 + v }) % 97
    });
    98 - rem
}

/// An IBAN surrogate of `value`'s country and length, its account part drawn again.
pub(crate) fn iban(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let compact: String = value.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect();
    let (country, rest) = (compact.get(..2)?, compact.get(4..)?);
    let valid = g.profile == SurrogateProfile::Valid && !g.unverified;
    (0..DRAWS).find_map(|_| {
        let bban = super::ids::redraw(rest, s);
        let check = check_digits(country, &bban);
        let digits = if valid { check } else { (check - 2 + 1 + s.below(96)) % 97 + 2 };
        let candidate = format!("{country}{digits:02}{bban}");
        (Scheme::Iban.is_valid(&candidate) == valid).then_some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openanonymizer_stdnum::custom;

    #[test]
    fn the_test_cards_pass_luhn_and_have_a_brand() {
        for c in TEST_CARDS {
            assert!(custom::luhn(c), "{c}");
            assert!(brand(c).is_some(), "{c}");
        }
    }

    #[test]
    fn check_digits_of_a_known_iban() {
        assert_eq!(check_digits("GB", "WEST12345698765432"), 82);
        assert_eq!(check_digits("ES", "21000418450200051332"), 91);
        assert_eq!(luhn_digit("411111111111111"), '1');
    }

    #[test]
    fn maestro_and_mir_are_brands() {
        for card in ["6304000000000000", "6759649826438453", "6761000000000006", "2200000000000004"] {
            assert!(brand(card).is_some(), "{card}");
        }
        assert_eq!(brand("6000000000000000"), None);
    }
}
