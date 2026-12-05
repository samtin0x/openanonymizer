//! The numbering plans against phonenumbers 9.0.43 on synthetic written numbers (the frozen gzip-compressed fixture
//! `tests/fixtures/phone_plan.jsonl.gz`, see `tests/fixtures/README.md`: example numbers of the metadata, their
//! mutations and random digit strings): parse errors, calling code, national significant number, validity,
//! possibility, number type, and the trunk-prefix lookups. Every record must agree.

use openanonymizer_core::detectors::phone::plan::{self, NumberType, ParseError};
use serde_json::Value;
use std::io::Read;

fn records() -> Vec<Value> {
    let gz = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/phone_plan.jsonl.gz")).unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(&gz[..]).read_to_string(&mut text).unwrap();
    text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// phonenumbers' `NumberParseException` error types.
fn error_code(e: ParseError) -> u64 {
    match e {
        ParseError::InvalidCountryCode => 0,
        ParseError::NotANumber => 1,
        ParseError::TooShortAfterIdd => 2,
        ParseError::TooShortNsn => 3,
        ParseError::TooLong => 4,
        ParseError::Unsupported => 99,
    }
}

fn type_name(t: NumberType) -> &'static str {
    match t {
        NumberType::FixedLine => "FIXED_LINE",
        NumberType::Mobile => "MOBILE",
        NumberType::FixedLineOrMobile => "FIXED_LINE_OR_MOBILE",
        NumberType::TollFree => "TOLL_FREE",
        NumberType::PremiumRate => "PREMIUM_RATE",
        NumberType::SharedCost => "SHARED_COST",
        NumberType::Voip => "VOIP",
        NumberType::PersonalNumber => "PERSONAL_NUMBER",
        NumberType::Pager => "PAGER",
        NumberType::Uan => "UAN",
        NumberType::Voicemail => "VOICEMAIL",
        NumberType::Unknown => "UNKNOWN",
    }
}

/// The record's verdict as computed by [`plan`], in the fixture's shape.
fn verdict(raw: &str, region: Option<&str>) -> Vec<Value> {
    let head = vec![Value::from(raw), region.map_or(Value::Null, Value::from)];
    match plan::parse(raw, region) {
        Err(e) => [head, vec![Value::from(error_code(e))]].concat(),
        Ok(n) => [
            head,
            vec![
                Value::Null,
                Value::from(n.country_code),
                Value::from(n.national_significant_number()),
                Value::from(plan::is_valid(&n)),
                Value::from(plan::is_possible(&n)),
                Value::from(type_name(plan::number_type(&n))),
            ],
        ]
        .concat(),
    }
}

fn trunk_verdict(region: &str, digits: &str) -> Vec<Value> {
    vec![
        Value::from("trunk"),
        Value::from(region),
        Value::from(digits),
        Value::from(plan::national_prefix(region)),
        plan::national_prefix_for_parsing_len(region, digits).map_or(Value::Null, Value::from),
    ]
}

#[test]
fn phonenumbers_verdicts() {
    let recs = records();
    assert!(recs.len() > 100_000);
    let mut bad = vec![];
    for r in &recs {
        let a = r.as_array().unwrap();
        let s = |i: usize| a[i].as_str();
        let got = if s(0) == Some("trunk") {
            trunk_verdict(s(1).unwrap(), s(2).unwrap())
        } else {
            verdict(s(0).unwrap(), s(1))
        };
        if &got != a {
            bad.push(format!("want {a:?}\n   got {got:?}"));
        }
    }
    assert!(bad.is_empty(), "{} of {} records differ:\n{}", bad.len(), recs.len(), bad[..bad.len().min(20)].join("\n"));
}
