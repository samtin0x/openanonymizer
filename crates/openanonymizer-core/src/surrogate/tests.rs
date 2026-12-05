use super::*;
use crate::detectors::phone::plan::NumberType;
use openanonymizer_stdnum::{custom, Scheme};
use proptest::prelude::*;

const TODAY: Date = (2026, 12, 1);

fn gen(kind: &str, value: &str, profile: SurrogateProfile, key: &PlaceholderKey) -> Option<String> {
    Rule::of(kind)?.surrogate(key, profile, TODAY, value, |_| true)
}

/// The class of each character: digits as `9`, capitals as `A`, small letters as `a`, the rest as it is.
fn shape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => '9',
            'A'..='Z' => 'A',
            'a'..='z' => 'a',
            _ => c,
        })
        .collect()
}

/// The layout of each person identifier type, with `#` for a digit and `A` for a letter.
static TEMPLATES: &[(&str, &str)] = &[
    ("AU_TFN", "#########"),
    ("BE_NATIONAL_NUMBER", "###########"),
    ("BG_EGN", "##########"),
    ("BR_CPF", "###########"),
    ("CA_SIN", "#########"),
    ("CH_AHV", "756##########"),
    ("CL_RUT", "#########"),
    ("CZ_RODNE_CISLO", "##########"),
    ("DE_STEUER_ID", "###########"),
    ("DO_CEDULA", "###########"),
    ("EE_LT_PERSONAL_CODE", "###########"),
    ("ES_DNI", "########A"),
    ("ES_NIE", "X#######A"),
    ("ES_NSS", "############"),
    ("FI_HETU", "######-###A"),
    ("FR_NIR", "###############"),
    ("GR_AMKA", "###########"),
    ("HU_TAJ", "#########"),
    ("HU_TAX_ID", "8#########"),
    ("IE_PPS", "#######AA"),
    ("IL_ID", "#########"),
    ("IN_AADHAAR", "############"),
    ("IN_VID", "################"),
    ("IT_CODICE_FISCALE", "AAAAAA##A##A###A"),
    ("JP_MY_NUMBER", "############"),
    ("KR_RRN", "#############"),
    ("LV_PERSONAS_KODS", "###########"),
    ("NL_BSN", "#########"),
    ("NO_FODSELSNUMMER", "###########"),
    ("PL_ID_CARD", "AAA######"),
    ("PL_PESEL", "###########"),
    ("PT_NIF", "#########"),
    ("RO_CNP", "#############"),
    ("RU_SNILS", "###########"),
    ("SA_NATIONAL_ID", "1#########"),
    ("SE_PERSONNUMMER", "##########"),
    ("SI_EMSO", "#############"),
    ("TH_PIN", "#############"),
    ("TR_TCKN", "###########"),
    ("TW_NATIONAL_ID", "A#########"),
    ("UK_NHS", "##########"),
    ("YU_JMBG", "#############"),
];

/// A synthetic valid identifier of each type in [`TEMPLATES`].
fn person_ids() -> Vec<(&'static str, String)> {
    let k = PlaceholderKey::new(b"synthetic originals");
    TEMPLATES
        .iter()
        .map(|&(kind, template)| {
            let template = template.replace('#', "0");
            let mut s = Stream::new(&k, stream::seed(&k, SurrogateProfile::Valid, kind, &template), 0);
            let v = ids::valid_like(kind, &template, &mut s, TODAY).unwrap_or_else(|| panic!("no {kind} sample"));
            (kind, v)
        })
        .collect()
}

/// `valid` with its last letter or digit changed so that it fails the check of `kind`.
fn failing_like(kind: &str, valid: &str) -> Option<String> {
    let mut chars: Vec<char> = valid.chars().collect();
    let last = chars.iter().rposition(char::is_ascii_alphanumeric)?;
    let options: Vec<char> = if chars[last].is_ascii_digit() { ('0'..='9').collect() } else { ('A'..='Z').collect() };
    options.into_iter().find_map(|c| {
        chars[last] = c;
        let v: String = chars.iter().collect();
        (ids::is_valid(kind, &v, TODAY) == Some(false)).then_some(v)
    })
}

fn key_strategy() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 1..40)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, ..ProptestConfig::default() })]

    #[test]
    fn person_ids_keep_their_layout_and_fail_or_pass_their_check(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for (kind, original) in person_ids() {
            let invalid = gen(kind, &original, SurrogateProfile::Invalid, &key).expect("an invalid surrogate");
            prop_assert_eq!(shape(&invalid), shape(&original), "{}", kind);
            prop_assert_eq!(ids::is_valid(kind, &invalid, TODAY), Some(false), "{} {}", kind, invalid);
            prop_assert_ne!(&invalid, &original);
            if let Some(valid) = gen(kind, &original, SurrogateProfile::Valid, &key) {
                prop_assert_eq!(shape(&valid), shape(&original), "{}", kind);
                prop_assert_eq!(ids::is_valid(kind, &valid, TODAY), Some(true), "{} {}", kind, valid);
            } else {
                prop_assert_eq!(kind, "CH_AHV", "only the 756 prefix makes a valid draw rare");
            }
        }
    }

    #[test]
    fn a_person_id_failing_its_check_gets_a_failing_surrogate(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for (kind, valid) in person_ids() {
            let Some(original) = failing_like(kind, &valid) else { continue };
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let out = gen(kind, &original, profile, &key).expect("a surrogate");
                prop_assert_eq!(shape(&out), shape(&original), "{}", kind);
                prop_assert_eq!(ids::is_valid(kind, &out, TODAY), Some(false), "{} {:?} {}", kind, profile, out);
            }
        }
    }

    #[test]
    fn an_nie_keeps_its_class_letter(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for (original, class) in [("X1234567L", "XYZ"), ("Y7654321G", "XYZ"), ("Z0000001R", "XYZ")] {
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let out = gen("ES_NIE", original, profile, &key).unwrap();
                prop_assert!(class.contains(&out[..1]), "{} -> {}", original, out);
            }
        }
    }

    #[test]
    fn no_word_of_a_secret_handle_or_address_survives(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for (kind, original) in [
            ("SECRET", "correct-horse-battery-staple"),
            ("SECRET", "MariaGarcia-1985"),
            ("SECRET", "Summer_Holiday_2024"),
            ("PROFILE_URL", "https://instagram.com/maria.garcia.1985?igsh=Zm9vYmFy"),
            ("PROFILE_URL", "https://stackoverflow.com/users/4815162/maria-garcia"),
            ("EMAIL", "maria.garcia@acme-holdings.com"),
        ] {
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let out = gen(kind, original, profile, &key).unwrap().to_lowercase();
                let words = original.split(|c: char| !c.is_ascii_alphanumeric());
                for word in words.filter(|w| w.len() >= 4 && w.chars().any(|c| c.is_ascii_alphabetic())) {
                    let kept = ["https", "instagram", "stackoverflow", "users", "igsh"];
                    if !kept.contains(&word) {
                        prop_assert!(!out.contains(&word.to_lowercase()), "{} -> {}", original, out);
                    }
                }
            }
        }
    }

    #[test]
    fn phones_keep_their_country_length_and_type(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for original in ["+34612345678", "612345678", "+14155552671", "2125550187", "+447400123456", "+4915123456789"] {
            let (_, kind, cc) = phone::validity(original);
            let invalid = gen("PHONE", original, SurrogateProfile::Invalid, &key).unwrap();
            let valid = gen("PHONE", original, SurrogateProfile::Valid, &key).unwrap();
            for s in [&invalid, &valid] {
                prop_assert_eq!(s.len(), original.len());
                prop_assert_eq!(s.starts_with('+'), original.starts_with('+'));
                prop_assert_ne!(s.as_str(), original);
            }
            let fiction = &invalid[invalid.len() - 7..invalid.len() - 2] == "55501";
            if cc == Some(1) && original.starts_with('+') {
                prop_assert!(fiction, "{}", invalid);
            } else {
                prop_assert!(fiction || !phone::validity(&invalid).0, "{} -> {}", original, invalid);
            }
            let (passes, valid_kind, valid_cc) = phone::validity(&valid);
            prop_assert!(passes, "{} -> {}", original, valid);
            prop_assert_eq!((valid_kind, valid_cc), (kind, cc));
        }
    }

    #[test]
    fn ibans_and_cards(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for original in ["ES9121000418450200051332", "DE44500105175407324931", "GB82WEST12345698765432"] {
            let invalid = gen("IBAN", original, SurrogateProfile::Invalid, &key).unwrap();
            let valid = gen("IBAN", original, SurrogateProfile::Valid, &key).unwrap();
            for s in [&invalid, &valid] {
                prop_assert_eq!(shape(s), shape(original));
                prop_assert_eq!(&s[..2], &original[..2]);
            }
            prop_assert!(!Scheme::Iban.is_valid(&invalid), "{}", invalid);
            prop_assert!(Scheme::Iban.is_valid(&valid), "{}", valid);
        }
        for original in ["4111111111111111", "5105105105105100", "378282246310005", "6011111111111117"] {
            let invalid = gen("CARD", original, SurrogateProfile::Invalid, &key).unwrap();
            let valid = gen("CARD", original, SurrogateProfile::Valid, &key).unwrap();
            for s in [&invalid, &valid] {
                prop_assert_eq!(s.len(), original.len());
                prop_assert_eq!(payment::brand(s), payment::brand(original));
            }
            prop_assert!(payment::TEST_CARDS.contains(&invalid.as_str()) || !custom::luhn(&invalid), "{}", invalid);
            prop_assert!(custom::luhn(&valid), "{}", valid);
            let unverified = gen("CARD_UNVERIFIED", original, SurrogateProfile::Valid, &key).unwrap();
            prop_assert!(!custom::luhn(&unverified));
        }
        for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
            let out = gen("CARD", "6012000000000003", profile, &key).unwrap();
            prop_assert!(out.starts_with('6') && payment::brand(&out).is_none(), "{}", out);
            prop_assert!(gen("CARD", "4111", profile, &key).is_none_or(|c| c.len() == 4));
        }
    }

    #[test]
    fn network_values_and_secrets(key in key_strategy()) {
        let key = PlaceholderKey::new(&key);
        for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
            let email = gen("EMAIL", "ana.garcia-82@gmail.com", profile, &key).unwrap();
            let (local, domain) = email.split_once('@').unwrap();
            prop_assert_eq!(shape(local), shape("ana.garcia-82"));
            prop_assert!(domain.ends_with(".example"));
            prop_assert_eq!(domain == "gmail.example", profile == SurrogateProfile::Valid);
            let url = gen("PROFILE_URL", "https://www.linkedin.com/in/jane-doe-123", profile, &key).unwrap();
            prop_assert!(url.starts_with("https://www.") && url.contains(".example/in/"), "{}", url);
            let v4: std::net::Ipv4Addr = gen("IP_ADDRESS", "81.2.69.160", profile, &key).unwrap().parse().unwrap();
            let net = [v4.octets()[0], v4.octets()[1], v4.octets()[2]];
            prop_assert!([[192, 0, 2], [198, 51, 100], [203, 0, 113]].contains(&net), "{}", v4);
            let v6: std::net::Ipv6Addr =
                gen("IP_ADDRESS", "2a00:1450:4001:82b::200e", profile, &key).unwrap().parse().unwrap();
            prop_assert_eq!(&v6.segments()[..2], &[0x2001, 0x0db8]);
            let mac = gen("MAC_ADDRESS", "001A2B3C4D5E", profile, &key).unwrap();
            let first = u8::from_str_radix(&mac[..2], 16).unwrap();
            prop_assert_eq!(first & 0x03, 0x02, "locally administered unicast: {}", mac);
            let imei = gen("IMEI", "358472136041273", profile, &key).unwrap();
            prop_assert_eq!(custom::luhn(&imei), profile == SurrogateProfile::Valid);
            prop_assert_eq!(imei.starts_with("35847213"), profile == SurrogateProfile::Valid);
            let token = gen("SECRET", "ghp_2wPpJ9sjQtvGYZ5aO0TtFbXrehwYZxNBwkfW", profile, &key).unwrap();
            prop_assert!(token.starts_with("ghp_") && token.len() == 40);
            prop_assert_eq!(shape(&token), shape("ghp_2wPpJ9sjQtvGYZ5aO0TtFbXrehwYZxNBwkfW"));
        }
    }
}

#[test]
fn generalised_values() {
    let key = PlaceholderKey::new(b"k");
    let dob = |v: &str| gen("DATE_OF_BIRTH", v, SurrogateProfile::Invalid, &key);
    assert_eq!(dob("14 March 1982").as_deref(), Some("1982"));
    assert_eq!(dob("03/11/1961").as_deref(), Some("1961"));
    assert_eq!(dob("31.12.1936").as_deref(), Some("90+"), "89 today, but the year allows 90");
    assert_eq!(dob("1.1.1937").as_deref(), Some("1937"));
    let age = |v: &str| gen("QUASI_AGE", v, SurrogateProfile::Valid, &key);
    assert_eq!(age("46").as_deref(), Some("40-49"));
    assert_eq!(age("7").as_deref(), Some("0-9"));
    assert_eq!(age("93").as_deref(), Some("90+"));
}

#[test]
fn a_surrogate_is_fixed_by_the_key_and_the_value() {
    let (a, b) = (PlaceholderKey::new(b"one"), PlaceholderKey::new(b"two"));
    let s = |k: &PlaceholderKey, v: &str| gen("PHONE", v, SurrogateProfile::Invalid, k).unwrap();
    assert_eq!(s(&a, "+34612345678"), s(&a, "+34612345678"));
    assert_ne!(s(&a, "+34612345678"), s(&b, "+34612345678"));
    assert_ne!(s(&a, "+34612345678"), s(&a, "+34612345679"));
    let iban = |p| gen("IBAN", "ES9121000418450200051332", p, &a).unwrap();
    let (invalid, valid) = (iban(SurrogateProfile::Invalid), iban(SurrogateProfile::Valid));
    assert_ne!(invalid[4..], valid[4..], "the profiles draw from different streams");
}

#[test]
fn a_spanish_mobile_stays_a_spanish_mobile_under_valid() {
    let key = PlaceholderKey::new(b"k");
    let s = gen("PHONE", "+34612345678", SurrogateProfile::Valid, &key).unwrap();
    assert!(s.starts_with("+34"));
    assert_eq!(phone::validity(&s), (true, Some(NumberType::Mobile), Some(34)));
}

#[test]
fn a_collision_takes_the_next_attempt() {
    let key = PlaceholderKey::new(b"k");
    let rule = Rule::of("PHONE").unwrap();
    let first = rule.surrogate(&key, SurrogateProfile::Invalid, TODAY, "+34612345678", |_| true).unwrap();
    let second = rule.surrogate(&key, SurrogateProfile::Invalid, TODAY, "+34612345678", |c| c != first).unwrap();
    assert_ne!(first, second);
    assert!(rule.surrogate(&key, SurrogateProfile::Invalid, TODAY, "+34612345678", |_| false).is_none());
}

#[test]
fn the_card_pool_is_used_once_per_attempt_then_luhn_fails() {
    let key = PlaceholderKey::new(b"k");
    let rule = Rule::of("CARD").unwrap();
    let mut taken: Vec<String> = vec![];
    for _ in 0..4 {
        let c = rule
            .surrogate(&key, SurrogateProfile::Invalid, TODAY, "4111111111111111", |c| !taken.iter().any(|t| t == c))
            .unwrap();
        taken.push(c);
    }
    assert!(taken[..2].iter().all(|c| payment::TEST_CARDS.contains(&c.as_str())), "{taken:?}");
    assert!(taken[2..].iter().all(|c| !custom::luhn(c) && c.starts_with('4')), "{taken:?}");
}

#[test]
fn types_without_a_rule_have_none() {
    for kind in ["PERSON", "ADDRESS", "SPECIAL_HEALTH", "QUASI_GENDER", "NATIONAL_ID", "UK_NINO", "UNSCANNED"] {
        assert!(Rule::of(kind).is_none(), "{kind}");
    }
    assert!(Rule::of("ES_DNI_CONT").is_some() && Rule::of("PHONE_UNVERIFIED").is_some());
}

#[test]
fn the_policy_lists_every_rule_once() {
    let rows = policy(SurrogateProfile::Valid);
    let mut kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
    kinds.dedup();
    assert_eq!(kinds.len(), rows.len());
    let phone = rows.iter().find(|r| r.kind == "PHONE").unwrap();
    assert!(phone.kept.contains(&"number type"));
    assert_eq!(rows.iter().find(|r| r.kind == "QUASI_AGE").unwrap().action, "generalise");
}

/// Synthetic numbers written without a calling code, valid in national plan `region`: `n` of `len` digits after
/// `lead`.
fn national_numbers(region: &str, lead: &str, len: usize, n: usize) -> Vec<String> {
    let k = PlaceholderKey::new(b"synthetic phones");
    let mut s = Stream::new(&k, stream::seed(&k, SurrogateProfile::Valid, region, lead), 0);
    let mut out = vec![];
    while out.len() < n {
        let v = format!("{lead}{}", s.digits(len - lead.len()));
        if phone::validity_in(&v, region).is_some() {
            out.push(v);
        }
    }
    out
}

#[test]
fn a_national_number_stays_valid_in_its_own_plan() {
    let key = PlaceholderKey::new(b"k");
    for (region, lead, len) in [("MX", "55", 10), ("PT", "9", 9), ("CH", "07", 10), ("IT", "06", 10), ("NL", "06", 10)]
    {
        for v in national_numbers(region, lead, len, 20) {
            let kind = phone::validity_in(&v, region);
            let valid = gen("PHONE", &v, SurrogateProfile::Valid, &key).unwrap();
            assert_eq!(phone::validity_in(&valid, region), kind, "{region}: {v} -> {valid}");
            let invalid = gen("PHONE", &v, SurrogateProfile::Invalid, &key).unwrap();
            let valid_in = crate::detectors::phone::REGIONS.iter().find(|r| phone::validity_in(&invalid, r).is_some());
            assert_eq!(valid_in, None, "{region}: {v} -> {invalid}");
        }
    }
}

#[test]
fn a_number_of_an_impossible_length_keeps_its_calling_code() {
    let key = PlaceholderKey::new(b"k");
    for value in ["+3461234567", "+35191234567", "+346123456789", "+4420794609581", "+1202555012"] {
        let code = crate::detectors::phone::plan::calling_code(&value[1..]).unwrap().to_string();
        for kind in ["PHONE", "PHONE_UNVERIFIED"] {
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let surrogate = gen(kind, value, profile, &key).unwrap_or_else(|| panic!("{kind} {profile:?} {value}"));
                assert!(surrogate.starts_with(&format!("+{code}")), "{kind} {profile:?}: {value} -> {surrogate}");
                assert_eq!(surrogate.len(), value.len(), "{value} -> {surrogate}");
                assert_ne!(surrogate, value);
                assert!(!phone::validity(&surrogate).0, "no plan accepts it: {surrogate}");
            }
        }
    }
}

#[test]
fn every_family_with_an_unverified_type_describes_it() {
    for f in FAMILIES {
        let has = f.kinds.iter().any(|k| k.ends_with("_UNVERIFIED"));
        assert_eq!(f.unverified.is_some(), has, "{}", f.name);
    }
}

#[test]
fn the_policy_of_an_unverified_type_says_what_its_surrogates_do() {
    let key = PlaceholderKey::new(b"k");
    for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
        let rows = policy(profile);
        let row = |kind: &str| rows.iter().find(|r| r.kind == kind).unwrap();
        for kind in ["CARD_UNVERIFIED", "IMEI_UNVERIFIED"] {
            assert_eq!(row(kind).validity, "failing the Luhn check", "{kind} {profile:?}");
        }
        assert!(!row("IMEI_UNVERIFIED").kept.iter().any(|k| k.contains("type allocation")), "{profile:?}");
        let phone = row("PHONE_UNVERIFIED");
        assert!(!phone.kept.contains(&"number type") && !phone.validity.contains("555"), "{profile:?}");
        assert!(phone.validity.starts_with("outside the numbering plan"), "{profile:?}");
        assert_eq!(row("IBAN_UNVERIFIED").validity, "wrong mod-97 check digits");
        assert_eq!(row("SECRET_UNVERIFIED").validity, row("SECRET").validity);

        // what the rows say is what the generators do
        let card = gen("CARD_UNVERIFIED", "4111111111111112", profile, &key).unwrap();
        assert!(!custom::luhn(&card) && !payment::TEST_CARDS.contains(&card.as_str()), "{card}");
        let imei = gen("IMEI_UNVERIFIED", "490154203237519", profile, &key).unwrap();
        assert!(!custom::luhn(&imei), "{imei}");
        let phone = gen("PHONE_UNVERIFIED", "+34612345678", profile, &key).unwrap();
        assert!(phone.starts_with("+34") && !phone::validity(&phone).0, "{phone}");
        let iban = gen("IBAN_UNVERIFIED", "ES9121000418450200051333", profile, &key).unwrap();
        assert!(iban.starts_with("ES") && !Scheme::Iban.is_valid(&iban), "{iban}");
    }
}

#[test]
fn a_number_of_an_impossible_length_keeps_its_international_prefix_and_calling_code() {
    let key = PlaceholderKey::new(b"k");
    for (value, kept) in [
        ("00346122601", "0034"),
        ("003461234567", "0034"),
        ("00493012", "0049"),
        ("00351912345", "00351"),
        ("0113461226018", "01134"),
        ("011346122601818", "01134"),
        ("0114420794609581", "01144"),
    ] {
        for kind in ["PHONE", "PHONE_UNVERIFIED"] {
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let surrogate = gen(kind, value, profile, &key).unwrap_or_else(|| panic!("{kind} {profile:?} {value}"));
                assert!(surrogate.starts_with(kept), "{kind} {profile:?}: {value} -> {surrogate}");
                assert_eq!(surrogate.len(), value.len(), "{value} -> {surrogate}");
                assert_ne!(surrogate, value);
                assert!(!phone::validity(&surrogate).0, "no plan accepts it: {surrogate}");
            }
        }
    }
}

#[test]
fn the_international_prefix_of_a_number_of_no_known_plan() {
    let prefix = |v: &str| phone::international_prefix(v, &v.chars().filter(char::is_ascii_digit).collect::<String>());
    assert_eq!(prefix("+3461234567"), "+34");
    assert_eq!(prefix("+0123456789"), "+", "no calling code starts with 0");
    assert_eq!(prefix("00346122601"), "0034");
    assert_eq!(prefix("00351912345"), "00351");
    assert_eq!(prefix("0001234567"), "00");
    assert_eq!(prefix("0113461226018"), "01134");
    assert_eq!(prefix("0110123456"), "", "no calling code after the 011");
    assert_eq!(prefix("612345678"), "");
}

#[test]
fn profiles_parse_display_and_refuse_their_former_names() {
    for p in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
        assert_eq!(p.as_str().parse::<SurrogateProfile>(), Ok(p));
        assert_eq!(SurrogateProfile::from_name(p.as_str()), Some(p));
        assert_eq!(p.to_string(), p.as_str());
    }
    assert_eq!(SurrogateProfile::default(), SurrogateProfile::Invalid);
    let loose = "loose".parse::<SurrogateProfile>().unwrap_err();
    assert_eq!(loose, Error::InvalidSurrogateProfile { value: "loose".to_owned() });
    assert!(loose.to_string().contains("expected \"invalid\" or \"valid\""), "{loose}");
    for (former, now) in [("strict", "invalid"), ("utility", "valid")] {
        assert_eq!(SurrogateProfile::from_name(former), None);
        let renamed = former.parse::<SurrogateProfile>().unwrap_err();
        assert_eq!(renamed, Error::InvalidSurrogateProfile { value: former.to_owned() });
        let message = format!("surrogate profile '{former}' was renamed to '{now}'");
        assert!(renamed.to_string().contains(&message), "{renamed}");
    }
}

#[test]
fn seeds_keep_the_former_profile_names() {
    // The seed tag is the profile's name from before the rename, so a key's surrogates did not change with it.
    let k = PlaceholderKey::new(b"k");
    for (profile, tag) in [(SurrogateProfile::Invalid, "strict"), (SurrogateProfile::Valid, "utility")] {
        let parts: [&[u8]; 6] = [b"oa-surrogate/v1/", tag.as_bytes(), b"\x1f", b"PHONE", b"\x1f", b"+34612345678"];
        assert_eq!(stream::seed(&k, profile, "PHONE", "+34612345678"), k.mac(&parts), "{profile}");
    }
}
