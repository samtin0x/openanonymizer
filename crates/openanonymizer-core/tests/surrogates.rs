//! Surrogate mode through the public API: layout kept, originals gone, re-analysis, release and mapping, keys and
//! the run manifest.
use openanonymizer_core::{Error, Manifest, Mapping, Reason, Redactor, Replace, SurrogateProfile};
use serde_json::Value;

const TEXT: &str = "Mi DNI es 48213067F, mi IBAN ES91 2100 0418 4502 0005 1332, tarjeta 4111 1111 1111 1111, \
                    móvil +34 612 345 678 y correo ana.example@gmail.com";
const ORIGINALS: [&str; 5] =
    ["48213067F", "ES91 2100 0418 4502 0005 1332", "4111 1111 1111 1111", "612 345 678", "ana.example"];
const KEY: &[u8] = b"a synthetic surrogate key";

fn redactor(profile: SurrogateProfile) -> Redactor {
    Redactor::builder().replace(Replace::Surrogate).surrogate_profile(profile).placeholder_key(KEY).build()
}

#[test]
fn valid_surrogates_are_found_again_as_the_same_types() {
    let r = redactor(SurrogateProfile::Valid);
    let out = r.redact(TEXT).unwrap();
    assert!(out.text.contains("@gmail.example"), "valid keeps a free-mail provider: {}", out.text);
    for original in ORIGINALS {
        assert!(!out.text.contains(original), "{original} in {}", out.text);
    }
    let again = Redactor::new().analyze(&out.text).unwrap().matches;
    let found: Vec<(&str, &str)> = again.iter().map(|m| (m.kind.as_str(), m.value.as_str())).collect();
    let want: Vec<&str> = out.matches.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), want, "{}", out.text);
    for (m, replacement) in again.iter().zip(&out.replacements) {
        let written: String = out.text.chars().skip(m.start).take(m.end - m.start).collect();
        assert_eq!(&written, replacement, "the surrogate is found where it was written");
    }
}

#[test]
fn invalid_surrogates_keep_the_layout_and_drop_the_originals() {
    let r = redactor(SurrogateProfile::Invalid);
    let out = r.redact(TEXT).unwrap();
    for original in ORIGINALS {
        assert!(!out.text.contains(original), "{original} in {}", out.text);
    }
    for (m, replacement) in out.matches.iter().zip(&out.replacements) {
        let raw: String = TEXT.chars().skip(m.start).take(m.end - m.start).collect();
        if m.kind != "EMAIL" {
            assert_eq!(replacement.chars().count(), raw.chars().count(), "{raw} -> {replacement}");
        }
    }
    assert!(out.text.contains("móvil +34 "), "the calling code is kept: {}", out.text);
    assert!(out.text.contains(".example") && !out.text.contains("gmail"), "invalid keeps no provider: {}", out.text);
    let found = Redactor::new().analyze(&out.text).unwrap().matches;
    let kinds: Vec<&str> = found.iter().map(|m| m.kind.as_str()).collect();
    assert!(kinds.contains(&"EMAIL") && kinds.contains(&"CARD"), "{kinds:?}");
    let dni = found.iter().find(|m| m.kind == "ES_DNI").expect("found again by its label");
    assert_eq!(dni.reason, Reason::Context, "an invalid DNI fails its check");
    assert_eq!(out.text, r.redact(TEXT).unwrap().text, "the same key gives the same surrogates");
}

#[test]
fn the_release_has_no_values_and_the_mapping_restores_them() {
    let r = redactor(SurrogateProfile::Invalid);
    let mut mapping = Mapping::new();
    let release = r.redact_release_json(TEXT, &mut mapping).unwrap();
    for original in ORIGINALS {
        assert!(!release.contains(original), "{original}");
    }
    let v: Value = serde_json::from_str(&release).unwrap();
    assert_eq!((v["replace"].as_str(), v["surrogate_profile"].as_str()), (Some("surrogate"), Some("invalid")));
    let text = v["text"].as_str().unwrap();
    let originals: Vec<String> = r.analyze(TEXT).unwrap().matches.into_iter().map(|m| m.value).collect();
    for (item, original) in v["replacements"].as_array().unwrap().iter().zip(&originals) {
        let offset = |k: &str| usize::try_from(item[k].as_u64().unwrap()).unwrap();
        let (start, end) = (offset("start"), offset("end"));
        let written: String = text.chars().skip(start).take(end - start).collect();
        assert_eq!(written, item["replacement"].as_str().unwrap());
        assert_eq!(mapping.value_of(&written), Some(original.as_str()), "{written}");
    }
    let json: Value = serde_json::from_str(&mapping.to_json()).unwrap();
    assert_eq!(json["entries"].as_array().unwrap().len(), mapping.len());
    assert!(mapping.iter().all(|e| e.surrogate));
}

#[test]
fn without_a_key_each_mapping_draws_its_own() {
    let r = Redactor::builder().replace(Replace::Surrogate).build();
    let text = "Write to ana.example@example.org, then to ana.example@example.org again";
    let (a, b) = (r.redact(text).unwrap(), r.redact(text).unwrap());
    assert_eq!(a.replacements[0], a.replacements[1], "one value, one surrogate within a mapping");
    assert_ne!(a.replacements[0], b.replacements[0], "a random key per mapping");
    let mut mapping = Mapping::new();
    let first = r.redact_with(text, &mut mapping).unwrap();
    assert_eq!(first.text, r.redact_with(text, &mut mapping).unwrap().text, "the mapping keeps its key");
}

#[test]
fn no_random_source_fails_closed() {
    let none: fn(&mut [u8]) -> bool = |_| false;
    let r = Redactor::builder().replace(Replace::Surrogate).random_from(none).build();
    let mut mapping = Mapping::new();
    assert_eq!(r.redact_with("mail ana.example@example.org", &mut mapping).unwrap_err(), Error::NoRandom);
    assert!(mapping.is_empty());
    let keyed = r.to_builder().placeholder_key(KEY).build();
    assert!(keyed.redact("mail ana.example@example.org").is_ok(), "a key needs no random source");
    let placeholders = Redactor::builder().random_from(none).build();
    assert!(placeholders.redact("mail ana.example@example.org").is_ok());
}

#[test]
fn keyed_placeholders_need_a_key() {
    let e = Redactor::builder().replace(Replace::Keyed).try_build().unwrap_err();
    assert!(matches!(e, Error::InvalidOption { .. }), "{e}");
    let r = Redactor::builder().placeholder_key(KEY).build();
    assert_eq!(r.replace(), Replace::Keyed);
    assert_eq!(r.to_builder().numbered_placeholders().build().replace(), Replace::Placeholder);
    assert_eq!(
        r.to_builder().replace(Replace::Surrogate).numbered_placeholders().build().replace(),
        Replace::Surrogate
    );
}

#[test]
fn types_without_a_rule_keep_placeholders() {
    let r = redactor(SurrogateProfile::Invalid);
    let out = r.redact("Patient: Laura Bennett\nPhone: +34 612 345 678").unwrap();
    assert!(out.text.starts_with("Patient: <PERSON_"), "{}", out.text);
    assert!(!out.text.contains("<PHONE"), "{}", out.text);
    let out = r.redact("Invoice from Northwind Traders Ltd, phone +34 612 345 678").unwrap();
    assert!(out.text.starts_with("Invoice from <ORGANIZATION_"), "{}", out.text);
    assert!(!out.text.contains("<PHONE"), "{}", out.text);
    let manifest: Value =
        serde_json::from_str(&r.manifest_json(&[r.redact_text_json("Acme Ltd").unwrap()]).unwrap()).unwrap();
    assert_eq!(manifest["options"]["categories"]["orgs"], true);
    assert_eq!(manifest["types"]["ORGANIZATION"]["action"], "keyed placeholder", "{manifest}");
    assert!(manifest["policy"]["rules"].get("ORGANIZATION").is_none());
}

#[test]
fn a_value_split_across_messages_gets_one_surrogate() {
    let r = redactor(SurrogateProfile::Invalid);
    let req =
        r#"[{"role": "user", "content": "my IBAN is ES91 2100 0418"}, {"role": "user", "content": "4502 0005 1332"}]"#;
    let out: Value = serde_json::from_str(&r.redact_messages_json(req).unwrap()).unwrap();
    let (a, b) = (out["messages"][0]["content"].as_str().unwrap(), out["messages"][1]["content"].as_str().unwrap());
    let head = a.strip_prefix("my IBAN is ").unwrap();
    assert_eq!((head.len(), b.len()), ("ES91 2100 0418".len(), "4502 0005 1332".len()), "{a} / {b}");
    let whole: String = format!("{head}{b}").chars().filter(|c| !c.is_whitespace()).collect();
    let single = r.redact("IBAN ES91 2100 0418 4502 0005 1332").unwrap();
    assert_eq!(whole, single.replacements[0].replace(' ', ""), "the pieces of one surrogate");
    assert_eq!(out["findings"][1]["type"], "IBAN_CONT");
    assert_eq!(out["surrogate_version"], "v1");
    assert!(out["replacements"].as_object().unwrap().values().all(|e| e["type"] == "IBAN"));
    let manifest: Value =
        serde_json::from_str(&r.manifest_json(&[r.redact_messages_json(req).unwrap()]).unwrap()).unwrap();
    assert_eq!(manifest["types"]["IBAN"]["count"], 2, "{manifest}");
    assert_eq!(manifest["types"]["IBAN"]["placeholders"], 0);
    assert!(manifest["types"].get("IBAN_CONT").is_none());
}

#[test]
fn the_manifest_names_the_options_and_counts_without_values() {
    let r = redactor(SurrogateProfile::Valid);
    let mut manifest = Manifest::new(&r);
    manifest.add(&r.redact(TEXT).unwrap());
    manifest.add_json(&r.redact_text_json("Patient: Laura Bennett").unwrap()).unwrap();
    let json = manifest.to_json();
    for original in ORIGINALS {
        assert!(!json.contains(original), "{original}");
    }
    assert!(!json.contains("synthetic"));
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["texts"], 2);
    assert_eq!(v["incomplete_texts"], 0);
    assert_eq!(v["options"]["replace"], "surrogate");
    assert_eq!(v["options"]["names_model"], "off", "Fast mode never runs the name tagger");
    assert_eq!(v["options"]["surrogate_profile"], "valid");
    assert_eq!(v["options"]["surrogate_version"], "v1");
    assert_eq!(v["options"]["key"]["source"], "caller");
    assert!(v["options"]["key"]["id"].as_str().unwrap().starts_with("hmac-sha256:"));
    assert_eq!(v["types"]["PHONE"]["count"], 1);
    assert_eq!(v["types"]["PHONE"]["placeholders"], 0);
    assert!(v["types"]["PHONE"]["kept"].as_array().unwrap().iter().any(|k| k == "number type"));
    assert_eq!(v["types"]["PERSON"]["action"], "keyed placeholder", "the fallback under a caller's key");
    assert_eq!(v["policy"]["default"], "keyed placeholder");
    assert_eq!(v["policy"]["rules"]["QUASI_AGE"]["action"], "generalise");
    assert!(r.manifest_json(&[r.redact_text_json(TEXT).unwrap()]).unwrap().contains(r#""texts":1"#));
    assert!(matches!(r.manifest_json(&["not json"]), Err(Error::Request { .. })));
}

#[test]
fn a_phone_surrogate_is_no_other_original_in_another_notation() {
    let r = redactor(SurrogateProfile::Valid);
    let first = r.redact("Llama al +34 612 345 678").unwrap().replacements[0].clone();
    let national = first.strip_prefix("+34 ").expect("a Spanish surrogate");
    let text = format!("Llama al +34 612 345 678 o al {national}");
    let out = r.redact(&text).unwrap();
    assert_eq!(out.replacements.len(), 2, "{}", out.text);
    assert_ne!(out.replacements[0], first, "the second number is an original of the call: {}", out.text);
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    assert!(!digits(&out.replacements[0]).ends_with(&digits(national)), "{}", out.text);
    let mut mapping = Mapping::new();
    let release = r.redact_release_json("Llama al +34 612 345 678", &mut mapping).unwrap();
    let written: Value = serde_json::from_str(&release).unwrap();
    let surrogate = written["replacements"][0]["replacement"].as_str().unwrap();
    let national = surrogate.strip_prefix("+34 ").unwrap();
    assert_eq!(mapping.value_of(national), Some("+34612345678"), "found in national notation too");
}

#[test]
fn a_split_value_without_slots_is_written_once() {
    let r = redactor(SurrogateProfile::Invalid);
    for (a, b, head, tail) in [
        ("mail me at ana.garcia.", "lopez@gmail.com please", "mail me at ", " please"),
        ("born on 14.03.", "1982", "born on 1982", ""),
    ] {
        let req = serde_json::json!([{"role": "user", "content": a}, {"role": "user", "content": b}]).to_string();
        let out: Value = serde_json::from_str(&r.redact_messages_json(&req).unwrap()).unwrap();
        let (first, second) = (out["messages"][0]["content"].as_str().unwrap(), &out["messages"][1]["content"]);
        assert!(first.starts_with(head), "{first}");
        assert_eq!(second, tail, "the tail piece is left empty: {first} / {second}");
        assert!(out["findings"][1]["type"].as_str().unwrap().ends_with("_CONT"));
    }
}

#[test]
fn a_scoped_key_keeps_releases_apart_and_the_manifest_says_so() {
    let scoped = |recipient: &str, release: &str| {
        redactor(SurrogateProfile::Invalid).to_builder().key_scope(recipient, release).build()
    };
    let text = "móvil +34 612 345 678";
    let (a, b) = (scoped("clinic", "2026-q4"), scoped("clinic", "2027-q1"));
    assert_ne!(a.redact(text).unwrap().text, b.redact(text).unwrap().text);
    assert_eq!(a.redact(text).unwrap().text, scoped("clinic", "2026-q4").redact(text).unwrap().text);
    assert_ne!(a.redact(text).unwrap().text, redactor(SurrogateProfile::Invalid).redact(text).unwrap().text);
    let scope = |r: &Redactor| -> Value { serde_json::from_str::<Value>(&Manifest::new(r).to_json()).unwrap() };
    assert_eq!(scope(&a)["options"]["key"]["scope"], "release");
    assert_eq!(scope(&redactor(SurrogateProfile::Invalid))["options"]["key"]["scope"], "cross-release");
    assert_ne!(scope(&a)["options"]["key"]["id"], scope(&b)["options"]["key"]["id"]);
    assert!(scope(&Redactor::new())["options"]["key"].get("scope").is_none());
    let bad = Redactor::builder().placeholder_key(KEY).key_scope("a\u{1f}b", "r").try_build();
    assert!(matches!(bad, Err(Error::InvalidOption { .. })));
}

#[test]
fn a_short_surrogate_key_is_refused() {
    let short = Redactor::builder().replace(Replace::Surrogate).placeholder_key(b"fifteen bytes..").try_build();
    assert!(matches!(short, Err(Error::InvalidOption { .. })));
    let enough = Redactor::builder().replace(Replace::Surrogate).placeholder_key(b"sixteen bytes...").try_build();
    assert!(enough.is_ok());
    assert!(Redactor::builder().placeholder_key(b"short").try_build().is_ok(), "keyed placeholders accept it");
}

#[test]
fn a_phone_written_with_an_international_prefix_keeps_it() {
    for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
        for (text, kept) in [("Llama al 0034 612 345 678", "Llama al 0034 "), ("Call 0044 7911 123456", "Call 0044 ")] {
            let out = redactor(profile).redact(text).unwrap();
            assert!(out.text.starts_with(kept), "{profile:?}: {text} -> {}", out.text);
            assert_eq!(out.text.chars().count(), text.chars().count(), "{}", out.text);
            if profile == SurrogateProfile::Valid {
                let again = Redactor::new().analyze(&out.text).unwrap().matches;
                let code = &kept[kept.len() - 3..kept.len() - 1];
                assert!(
                    again.iter().any(|m| m.kind == "PHONE" && m.value.starts_with(&format!("+{code}"))),
                    "{} -> {again:?}",
                    out.text
                );
            }
        }
    }
}

#[test]
fn a_phone_of_an_impossible_length_keeps_its_calling_code() {
    for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
        for (text, kept) in [
            ("Llámame al teléfono +34 612 345 67", "Llámame al teléfono +34 "),
            ("Ligue para o telefone +351 912 345 67", "Ligue para o telefone +351 "),
            ("Llámame al teléfono +34 612 345 6789", "Llámame al teléfono +34 "),
        ] {
            let out = redactor(profile).redact(text).unwrap();
            assert_eq!(out.matches.len(), 1, "{text}: {:?}", out.matches);
            assert!(out.text.starts_with(kept), "{profile:?}: {text} -> {}", out.text);
            assert_eq!(out.text.chars().count(), text.chars().count(), "{}", out.text);
        }
    }
}

#[test]
fn a_phone_of_an_impossible_length_keeps_its_international_prefix_and_calling_code() {
    for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
        for (text, kept) in [
            ("Llámame al teléfono 00 34 612 2601", "Llámame al teléfono 00 34 "),
            ("Llámame al teléfono 0034 612 2601", "Llámame al teléfono 0034 "),
            ("Llámame al teléfono 011 34 612 260 18", "Llámame al teléfono 011 34 "),
            ("Llámame al teléfono 011 34 612 260 1818", "Llámame al teléfono 011 34 "),
            ("Telefon: 00 49 30 12", "Telefon: 00 49 "),
        ] {
            let out = redactor(profile).redact(text).unwrap();
            assert_eq!(out.matches.len(), 1, "{text}: {:?}", out.matches);
            assert!(out.text.starts_with(kept), "{profile:?}: {text} -> {}", out.text);
            assert_eq!(out.text.chars().count(), text.chars().count(), "{}", out.text);
            assert_ne!(out.text, text);
        }
    }
}

/// A judge that scores nothing as personal.
#[derive(Debug)]
struct NoJudge;

impl openanonymizer_core::Scorer for NoJudge {
    fn score(&self, inputs: &[String]) -> Result<Vec<f32>, Error> {
        Ok(vec![0.0; inputs.len()])
    }
}

#[test]
fn the_manifest_records_the_name_tagger_setting_of_full_mode() {
    use openanonymizer_core::{Mode, NamesModel};
    let names_model = |r: &Redactor| -> Value {
        serde_json::from_str::<Value>(&Manifest::new(r).to_json()).unwrap()["options"]["names_model"].clone()
    };
    let full = Redactor::builder().mode(Mode::Full).judge(std::sync::Arc::new(NoJudge)).build();
    assert_eq!(names_model(&full), "auto", "the default");
    assert_eq!(names_model(&full.to_builder().names_model(NamesModel::Off).build()), "off");
}
