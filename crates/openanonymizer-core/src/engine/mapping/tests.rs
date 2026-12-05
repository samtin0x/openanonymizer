use super::*;

#[test]
fn mapping_numbers_placeholders_per_type_in_first_seen_order() {
    let mut map = Mapping::new();
    assert!(map.is_empty());
    assert_eq!(map.placeholder("EMAIL", "a@example.org"), "<EMAIL_1>");
    assert_eq!(map.placeholder("IBAN", "DE00"), "<IBAN_1>");
    assert_eq!(map.placeholder("EMAIL", "b@example.org"), "<EMAIL_2>");
    assert_eq!(map.placeholder("EMAIL", "a@example.org"), "<EMAIL_1>", "a value keeps its placeholder");
    assert_eq!(map.len(), 3);
    let all: Vec<(&str, &str, &str)> = map.iter().map(|e| (e.placeholder, e.kind, e.value)).collect();
    assert_eq!(
        all,
        [
            ("<EMAIL_1>", "EMAIL", "a@example.org"),
            ("<IBAN_1>", "IBAN", "DE00"),
            ("<EMAIL_2>", "EMAIL", "b@example.org")
        ]
    );
}

#[test]
fn mapping_keys_on_type_and_value() {
    let mut map = Mapping::new();
    let a = map.placeholder("ES_DNI", "1").to_owned();
    let b = map.placeholder("NL_BSN", "1").to_owned();
    assert_eq!((a.as_str(), b.as_str()), ("<ES_DNI_1>", "<NL_BSN_1>"));
    // values are compared exactly (no case folding)
    assert_eq!(map.placeholder("EMAIL", "A@example.org"), "<EMAIL_1>");
    assert_eq!(map.placeholder("EMAIL", "a@example.org"), "<EMAIL_2>");
}

#[test]
fn mapping_looks_up_values_by_placeholder() {
    let mut map = Mapping::new();
    map.placeholder("EMAIL", "a@example.org");
    assert_eq!(map.value_of("<EMAIL_1>"), Some("a@example.org"));
    assert_eq!(map.value_of("<EMAIL_2>"), None);
    assert_eq!(map.value_of("EMAIL_1"), None);
}

// ---- keyed placeholders ------------------------------------------------------------------------------------

fn keyed(key: &PlaceholderKey, length: usize) -> Naming<'_> {
    Naming::Keyed { key, length }
}

#[test]
fn keyed_placeholders_are_the_digest_prefix() {
    let key = PlaceholderKey::new(b"synthetic key");
    let mut map = Mapping::new();
    let i = map.intern("EMAIL", "ana@example.org", keyed(&key, 12));
    assert_eq!(map.placeholder_at(i), "<EMAIL_29cd89123721>");
    assert_eq!(map.intern("EMAIL", "ana@example.org", keyed(&key, 16)), i, "a value keeps its placeholder");
    assert_eq!(map.value_of("<EMAIL_29cd89123721>"), Some("ana@example.org"));
    let mut other = Mapping::new();
    other.intern("IBAN", "DE00", keyed(&key, 12));
    let j = other.intern("EMAIL", "ana@example.org", keyed(&key, 12));
    assert_eq!(other.placeholder_at(j), "<EMAIL_29cd89123721>", "independent of the mapping's other entries");
}

/// Values of `kind` whose digests start with the same `n` hex digits, the first two found.
fn colliding(key: &PlaceholderKey, kind: &str, n: usize) -> (String, String) {
    let mut seen: HashMap<String, String> = HashMap::new();
    for k in 0.. {
        let value = format!("user{k}@example.org");
        let digest = key.digest_hex(kind, &value);
        if let Some(first) = seen.insert(digest[..n].to_owned(), value.clone()) {
            return (first, value);
        }
    }
    unreachable!("the loop returns on the first repeated prefix")
}

#[test]
fn a_colliding_tag_gets_the_next_longer_prefix() {
    let key = PlaceholderKey::new(b"synthetic key");
    let (a, b) = colliding(&key, "EMAIL", 1);
    let (da, db) = (key.digest_hex("EMAIL", &a), key.digest_hex("EMAIL", &b));
    assert_eq!(da[..1], db[..1]);
    let mut map = Mapping::new();
    let ia = map.intern("EMAIL", &a, keyed(&key, 1));
    let ib = map.intern("EMAIL", &b, keyed(&key, 1));
    assert_eq!(map.placeholder_at(ia), format!("<EMAIL_{}>", &da[..1]));
    assert_eq!(map.placeholder_at(ib), format!("<EMAIL_{}>", &db[..2]), "the later value gets one more digit");
    assert_eq!(map.value_of(&format!("<EMAIL_{}>", &db[..2])), Some(b.as_str()));
    // the first-seen order decides, the same way every time
    let mut again = Mapping::new();
    again.intern("EMAIL", &a, keyed(&key, 1));
    again.intern("EMAIL", &b, keyed(&key, 1));
    assert_eq!(again.iter().collect::<Vec<_>>(), map.iter().collect::<Vec<_>>());
    let mut reversed = Mapping::new();
    reversed.intern("EMAIL", &b, keyed(&key, 1));
    reversed.intern("EMAIL", &a, keyed(&key, 1));
    assert_eq!(reversed.placeholder_at(1), format!("<EMAIL_{}>", &da[..2]));
}

#[test]
fn a_tag_taken_at_every_length_up_to_the_last_grows_to_the_full_digest() {
    let key = PlaceholderKey::new(b"synthetic key");
    let value = "ana@example.org";
    let digest = key.digest_hex("EMAIL", value);
    let mut map = Mapping::new();
    // other values already hold every prefix but the full digest
    for n in 1..digest.len() {
        let i = map.entries.len();
        map.by_placeholder.insert(format!("<EMAIL_{}>", &digest[..n]), i);
        map.entries.push(Owned {
            placeholder: String::new(),
            kind: "EMAIL".into(),
            value: format!("v{n}"),
            form: Form::Placeholder,
        });
    }
    let i = map.intern("EMAIL", value, keyed(&key, 1));
    assert_eq!(map.placeholder_at(i), format!("<EMAIL_{digest}>"));
}

#[test]
fn types_never_share_a_keyed_placeholder() {
    let key = PlaceholderKey::new(b"synthetic key");
    let mut map = Mapping::new();
    let a = map.intern("ES_DNI", "1", keyed(&key, 8));
    let b = map.intern("NL_BSN", "1", keyed(&key, 8));
    assert!(map.placeholder_at(a).starts_with("<ES_DNI_") && map.placeholder_at(b).starts_with("<NL_BSN_"));
    assert_eq!(map.placeholder_at(a).len(), "<ES_DNI_>".len() + 8);
}

// ---- apply ----------------------------------------------------------------------------------------------------

#[test]
fn apply_replaces_spans_in_order_and_skips_overlaps() {
    let t = Text::new("0123456789");
    let mut reps = vec![(6, 8, "<B>"), (1, 3, "<A>"), (2, 5, "<X>")];
    assert_eq!(apply(&t, &mut reps), "0<A>345<B>89");
}

#[test]
fn apply_uses_code_point_offsets() {
    let t = Text::new("\u{e9}\u{1f600} ab \u{20ac}");
    let mut reps = vec![(3, 5, "<X>")];
    assert_eq!(apply(&t, &mut reps), "\u{e9}\u{1f600} <X> \u{20ac}");
    assert_eq!(apply(&t, &mut []), t.as_str());
}
