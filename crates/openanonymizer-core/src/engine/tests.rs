//! Tests of the redactor: options, placeholders, offsets in the JSON, batches, the input size limit and what a
//! call returns when a scan stops early.

use super::*;
use crate::detectors::Reason;

/// A fixed "today", so date-dependent checks cannot change the expectations.
pub(super) fn today() -> Date {
    Date::new(2026, 1, 15).unwrap()
}

pub(super) fn redactor() -> Redactor {
    Redactor::builder().today(today()).build()
}

impl Redactor {
    /// The pipeline on `s` with the fixed test date.
    fn find_today(&self, s: &str) -> Vec<Match> {
        self.find(s, today().ymd())
    }
}

pub(super) fn m(a: usize, b: usize, r: Reason) -> Match {
    Match::new(a, b, "T", "v", r)
}

pub(super) fn spans(ms: &[Match]) -> Vec<(usize, usize, &str)> {
    ms.iter().map(|m| (m.start, m.end, m.kind.as_str())).collect()
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn public_types_are_send_and_sync() {
    assert_send_sync::<Redactor>();
    assert_send_sync::<Mapping>();
    assert_send_sync::<Redaction>();
}

#[test]
fn builder_sets_every_option() {
    let d = Redactor::new();
    assert_eq!((d.spoken(), d.strict(), d.today()), (true, false, None));
    let r = Redactor::builder().spoken(false).strict(true).today(today()).build();
    assert_eq!((r.spoken(), r.strict(), r.today()), (false, true, Some(today())));
    let back = r.to_builder().clock().build();
    assert_eq!((back.spoken(), back.strict(), back.today()), (false, true, None), "to_builder keeps the rest");
    let def = Redactor::default();
    assert_eq!((def.spoken(), def.strict(), def.today()), (d.spoken(), d.strict(), d.today()));
}

#[test]
fn today_is_fixed_or_read_on_every_call() {
    fn eve() -> Date {
        Date::new(2025, 12, 31).unwrap()
    }
    let from = Redactor::builder().today_from(eve).build();
    assert_eq!(from.today(), None, "a source is read per call, not fixed");
    assert_eq!(from.today_now(), Ok(eve()));
    assert_eq!(redactor().today_now(), Ok(today()));
    assert_eq!(redactor().to_builder().clock().build().today(), None);
    #[cfg(not(target_arch = "wasm32"))]
    assert!(Redactor::new().today_now().unwrap() >= today());
}

#[test]
fn texts_shorter_than_five_code_points_have_no_matches() {
    let r = redactor();
    for s in ["", "a@b", "ab@c", "\u{1f600}\u{1f600}\u{1f600}\u{1f600}"] {
        assert!(r.find_today(s).is_empty(), "{s:?}");
    }
    assert_eq!(spans(&r.find_today("a@b.co")), [(0, 6, "EMAIL")]);
}

#[test]
fn redact_replaces_each_match_with_its_placeholder() {
    let out = redactor().redact("DNI 48213067F, mail ana.example@example.org, DNI 48213067F").unwrap();
    assert_eq!(out.text, "DNI <ES_DNI_1>, mail <EMAIL_1>, DNI <ES_DNI_1>");
    assert_eq!(spans(&out.matches), [(4, 13, "ES_DNI"), (20, 43, "EMAIL"), (49, 58, "ES_DNI")]);
}

#[test]
fn redact_with_continues_a_mapping() {
    let r = redactor();
    let mut map = Mapping::new();
    assert_eq!(r.redact_with("mail a@example.org", &mut map).unwrap().text, "mail <EMAIL_1>");
    assert_eq!(r.redact_with("mail b@example.org", &mut map).unwrap().text, "mail <EMAIL_2>");
    assert_eq!(r.redact_with("again a@example.org", &mut map).unwrap().text, "again <EMAIL_1>");
    assert_eq!(map.len(), 2);
    // redact() always starts from an empty mapping
    assert_eq!(r.redact("mail b@example.org").unwrap().text, "mail <EMAIL_1>");
}

#[test]
fn spoken_option_switches_the_spoken_view() {
    let s = "call four eight two one three zero six seven F please";
    let on = redactor().find_today(s);
    assert_eq!(spans(&on), [(5, 46, "ES_DNI")]);
    assert_eq!(on[0].value, "48213067F", "the value is the normalised digits");
    assert!(redactor().to_builder().spoken(false).build().find_today(s).is_empty());
}

#[test]
fn normalised_views_report_original_offsets_and_normalised_values() {
    let r = redactor();
    for (s, start, end) in [
        ("DNI 4821 3067 F", 4, 15),       // group separators
        ("DNI 48213O67F", 4, 13),         // a lookalike letter
        ("DNI 4821\u{200b}3067F", 4, 14), // a zero-width space
        ("DNI \u{ff14}\u{ff18}\u{ff12}\u{ff11}\u{ff13}\u{ff10}\u{ff16}\u{ff17}\u{ff26}", 4, 13), // fullwidth
        ("DNI \u{664}\u{668}\u{662}\u{661}\u{663}\u{660}\u{666}\u{667}F", 4, 13), // Arabic-Indic
    ] {
        let ms = r.find_today(s);
        assert_eq!(spans(&ms), [(start, end, "ES_DNI")], "{s:?}");
        assert_eq!(ms[0].value, "48213067F", "{s:?}");
    }
}

#[test]
fn json_reports_code_point_and_byte_offsets() {
    let s = "\u{dc}n\u{ef}c\u{f6}d\u{e9} caf\u{e9} \u{2014} DNI 48213067F \u{2713}";
    let json: serde_json::Value = serde_json::from_str(&redactor().redact_text_json(s).unwrap()).unwrap();
    assert_eq!(json["text"], "\u{dc}n\u{ef}c\u{f6}d\u{e9} caf\u{e9} \u{2014} DNI <ES_DNI_1> \u{2713}");
    let m = &json["matches"][0];
    assert_eq!((m["start"].as_u64(), m["end"].as_u64()), (Some(19), Some(28)));
    assert_eq!((m["byte_start"].as_u64(), m["byte_end"].as_u64()), (Some(26), Some(35)));
    assert_eq!(&s[26..35], "48213067F");
    assert_eq!((m["type"].as_str(), m["reason"].as_str()), (Some("ES_DNI"), Some("checksum")));
    assert_eq!(m["placeholder"], "<ES_DNI_1>");
    let keys: Vec<&str> = m.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["start", "end", "byte_start", "byte_end", "type", "value", "reason", "placeholder"]);
}

#[test]
fn json_of_a_text_without_matches() {
    assert_eq!(
        redactor().redact_text_json("nothing to see").unwrap(),
        r#"{"text":"nothing to see","matches":[],"complete":true}"#
    );
    assert_eq!(redactor().redact_text_json("").unwrap(), r#"{"text":"","matches":[],"complete":true}"#);
}

#[test]
fn stats_do_not_change_the_matches() {
    let s = "DNI 48213067F, mail ana.example@example.org";
    let r = redactor();
    let (found, st) = r.analyze_with_stats(s).unwrap();
    assert_eq!(found.matches, r.find_today(s));
    assert_eq!(st.matches.get("ES_DNI"), Some(&1));
    assert_eq!(st.matches.get("EMAIL"), Some(&1));
    assert_eq!(st.counts.get("resolve_out"), Some(&2));
    let json: serde_json::Value = serde_json::to_value(&st).unwrap();
    assert_eq!(json["matches"]["ES_DNI"], 1);
}

#[test]
fn batch_apis_match_one_call_per_text() {
    let r = redactor();
    let texts = ["DNI 48213067F", "", "mail ana.example@example.org", "nothing"];
    let one: Vec<_> = texts.iter().map(|t| r.analyze(t)).collect();
    assert_eq!(r.analyze_batch(&texts), one);
    let one: Vec<_> = texts.iter().map(|t| r.redact_text_json(t)).collect();
    assert_eq!(r.redact_batch_json(&texts), one);
    assert!(r.analyze_batch::<&str>(&[]).is_empty());
}

#[test]
fn an_input_over_the_size_limit_fails_before_any_work() {
    let r = redactor().to_builder().max_input_bytes(16).build();
    assert_eq!(r.max_input_bytes(), 16);
    assert_eq!(Redactor::new().max_input_bytes(), DEFAULT_MAX_INPUT_BYTES);
    let fits = "DNI 48213067F \u{e9}"; // 16 bytes, 15 code points
    assert_eq!(fits.len(), 16);
    assert_eq!(spans(&r.analyze(fits).unwrap().matches), [(4, 13, "ES_DNI")]);
    let over = "DNI 48213067F \u{e9}!";
    let err = Error::InputTooLarge { len: 17, limit: 16 };
    assert_eq!(r.analyze(over), Err(err.clone()));
    assert_eq!(r.redact(over), Err(err.clone()));
    assert_eq!(r.redact_text_json(over), Err(err.clone()));
    let mut mapping = Mapping::new();
    assert_eq!(r.redact_with(over, &mut mapping), Err(err.clone()));
    assert!(mapping.is_empty(), "a refused call adds nothing to the mapping");
    assert_eq!(r.analyze_with_stats(over).map(|_| ()), Err(err.clone()));
    assert_eq!(r.analyze_batch(&[fits, over])[1], Err(err.clone()));
    assert!(r.analyze_batch(&[fits, over])[0].is_ok(), "only the long text fails");
    assert_eq!(err.to_string(), "input too large: 17 bytes, the limit is 16");
    assert_eq!(r.redact_batch_json(&[over])[0], Err(err));
}

#[test]
fn the_size_limit_of_a_chat_request_covers_all_its_texts() {
    let r = redactor().to_builder().max_input_bytes(20).build();
    let ok = [Message::new("user", "DNI 48213067F"), Message::new("assistant", "noted")];
    assert!(r.redact_messages(&ok).is_ok());
    let over = [Message::new("user", "DNI 48213067F"), Message::with_parts("assistant", ["noted", "ok!"])];
    assert_eq!(r.redact_messages(&over).map(|_| ()), Err(Error::InputTooLarge { len: 21, limit: 20 }));
    let json = r#"[{"role":"user","content":"hi"}]"#;
    assert_eq!(json.len(), 32);
    assert_eq!(r.redact_messages_json(json), Err(Error::InputTooLarge { len: 32, limit: 20 }));
}

// ---- scans that stop early ----------------------------------------------------------------------------------

/// Makes the first backtracking run of every scan on this thread stop, until dropped.
struct StopFirstRun;

impl StopFirstRun {
    fn new() -> StopFirstRun {
        limits::stop_run_in_tests(Some(1));
        StopFirstRun
    }
}

impl Drop for StopFirstRun {
    fn drop(&mut self) {
        limits::stop_run_in_tests(None);
    }
}

/// A text whose scan starts at least one backtracking run.
const STOPPABLE: &str = "DNI 48213067F, mail ana.example@example.org, phone: 612 345 678";

fn with_policy(p: LimitPolicy) -> Redactor {
    redactor().to_builder().on_limit(p).build()
}

#[test]
fn a_complete_scan_says_so() {
    let found = redactor().analyze(STOPPABLE).unwrap();
    assert!(found.complete);
    let (_, st) = redactor().analyze_with_stats(STOPPABLE).unwrap();
    assert!(st.counts["backtrack_runs"] >= 1, "the text exercises the backtracking engine");
    assert!(!st.counts.contains_key("incomplete"));
    assert!(redactor().redact(STOPPABLE).unwrap().complete);
    assert!(redactor().redact_text_json(STOPPABLE).unwrap().ends_with(r#","complete":true}"#));
    assert_eq!(Redactor::new().on_limit(), LimitPolicy::Mask);
}

#[test]
fn mask_replaces_the_whole_text_of_an_incomplete_scan() {
    let _stop = StopFirstRun::new();
    let r = with_policy(LimitPolicy::Mask);
    let n = STOPPABLE.chars().count();
    let found = r.analyze(STOPPABLE).unwrap();
    assert!(!found.complete);
    assert_eq!(found.matches, [Match::new(0, n, UNSCANNED, STOPPABLE, Reason::Limit)]);
    let out = r.redact(STOPPABLE).unwrap();
    assert_eq!((out.text.as_str(), out.complete), ("<UNSCANNED_1>", false));
    let json: serde_json::Value = serde_json::from_str(&r.redact_text_json(STOPPABLE).unwrap()).unwrap();
    assert_eq!(json["text"], "<UNSCANNED_1>");
    assert_eq!(json["complete"], false);
    assert_eq!(json["matches"][0]["reason"], "limit");
    assert_eq!(json["matches"][0]["byte_end"], STOPPABLE.len());
    let (_, st) = r.analyze_with_stats(STOPPABLE).unwrap();
    assert_eq!(st.counts.get("incomplete"), Some(&1));
}

#[test]
fn refuse_fails_an_incomplete_scan() {
    let _stop = StopFirstRun::new();
    let r = with_policy(LimitPolicy::Refuse);
    assert_eq!(r.analyze(STOPPABLE), Err(Error::Incomplete));
    assert_eq!(r.redact(STOPPABLE), Err(Error::Incomplete));
    assert_eq!(r.redact_text_json(STOPPABLE), Err(Error::Incomplete));
    let mut mapping = Mapping::new();
    assert_eq!(r.redact_with(STOPPABLE, &mut mapping), Err(Error::Incomplete));
    assert!(mapping.is_empty());
    assert!(r.analyze("short").is_ok(), "a text too short to analyse runs nothing and is complete");
}

#[test]
fn report_returns_what_was_found_flagged_incomplete() {
    let complete = redactor().analyze(STOPPABLE).unwrap();
    let _stop = StopFirstRun::new();
    let found = with_policy(LimitPolicy::Report).analyze(STOPPABLE).unwrap();
    assert!(!found.complete);
    assert!(found.matches.iter().all(|m| m.kind != UNSCANNED));
    assert!(found.matches.len() <= complete.matches.len(), "a skipped rule can only lose matches");
    let json = with_policy(LimitPolicy::Report).redact_text_json(STOPPABLE).unwrap();
    assert!(json.ends_with(r#","complete":false}"#), "{json}");
}

#[test]
fn an_incomplete_chat_text_is_masked_or_refused_as_a_whole() {
    let msgs = [Message::new("user", STOPPABLE), Message::new("assistant", "ok"), Message::new("user", "and the rest")];
    assert!(redactor().redact_messages(&msgs).unwrap().complete);
    let _stop = StopFirstRun::new();
    let out = with_policy(LimitPolicy::Mask).redact_messages(&msgs).unwrap();
    assert!(!out.complete);
    assert_eq!(out.messages[0].parts[0], "<UNSCANNED_1>");
    assert_eq!(out.messages[1].parts[0], "ok", "too short to analyse: nothing ran, nothing to mask");
    assert_eq!(out.messages[2].parts[0], "<UNSCANNED_2>", "the junction with an incomplete text masks both");
    assert_eq!(out.findings[0].kind, UNSCANNED);
    let req = serde_json::json!([{"role": "user", "content": STOPPABLE}]).to_string();
    let json: serde_json::Value =
        serde_json::from_str(&with_policy(LimitPolicy::Mask).redact_messages_json(&req).unwrap()).unwrap();
    assert_eq!(
        (json["messages"][0]["content"].as_str(), json["complete"].as_bool()),
        (Some("<UNSCANNED_1>"), Some(false))
    );
    assert_eq!(with_policy(LimitPolicy::Refuse).redact_messages(&msgs).map(|_| ()), Err(Error::Incomplete));
    assert_eq!(with_policy(LimitPolicy::Refuse).redact_messages_json(&req), Err(Error::Incomplete));
    let reported = with_policy(LimitPolicy::Report).redact_messages(&msgs).unwrap();
    assert!(!reported.complete);
    assert!(reported.findings.iter().all(|f| f.kind != UNSCANNED));
}

// ---- keyed placeholders -------------------------------------------------------------------------------------

const KEY: &[u8] = b"a synthetic placeholder key";

fn keyed() -> Redactor {
    redactor().to_builder().placeholder_key(KEY).build()
}

/// The keyed placeholder of (`kind`, `value`) with `digits` hex digits, when no other value took it first.
fn tag(kind: &str, value: &str, digits: usize) -> String {
    format!("<{kind}_{}>", &PlaceholderKey::new(KEY).digest_hex(kind, value)[..digits])
}

#[test]
fn placeholders_are_numbered_unless_a_key_is_given() {
    let r = redactor();
    assert!(!r.keyed_placeholders());
    assert_eq!(r.placeholder_length(), DEFAULT_PLACEHOLDER_LENGTH);
    assert_eq!(r.redact("Write to ana.example@example.org").unwrap().text, "Write to <EMAIL_1>");
    let k = keyed();
    assert!(k.keyed_placeholders());
    let unkeyed = k.to_builder().numbered_placeholders().build();
    assert!(!unkeyed.keyed_placeholders());
    assert_eq!(unkeyed.redact_text_json("DNI 48213067F"), r.redact_text_json("DNI 48213067F"));
}

#[test]
fn a_keyed_placeholder_is_the_digest_of_type_and_value() {
    let out =
        keyed().redact("Write to ana.example@example.org, cc bo@example.net and ana.example@example.org").unwrap();
    let (a, b) = (tag("EMAIL", "ana.example@example.org", 12), tag("EMAIL", "bo@example.net", 12));
    assert_eq!(out.text, format!("Write to {a}, cc {b} and {a}"));
    let short = keyed().to_builder().placeholder_length(8).build();
    assert_eq!(short.redact("DNI 48213067F").unwrap().text, format!("DNI {}", tag("ES_DNI", "48213067F", 8)));
    let long = keyed().to_builder().placeholder_length(16).build();
    assert_eq!(long.redact("DNI 48213067F").unwrap().text, format!("DNI {}", tag("ES_DNI", "48213067F", 16)));
    let other = redactor().to_builder().placeholder_key(b"another synthetic key").build();
    assert_ne!(other.redact("DNI 48213067F").unwrap().text, keyed().redact("DNI 48213067F").unwrap().text);
}

#[test]
fn keyed_placeholders_are_the_same_in_every_call_and_every_api() {
    let text = "DNI 48213067F, mail ana.example@example.org";
    let dni = tag("ES_DNI", "48213067F", 12);
    let r = keyed();
    assert_eq!(r.redact(text).unwrap().text, keyed().redact(text).unwrap().text, "a separate redactor agrees");
    let json: serde_json::Value = serde_json::from_str(&r.redact_text_json(text).unwrap()).unwrap();
    assert_eq!(json["matches"][0]["placeholder"], dni.as_str());
    assert_eq!(json["text"], r.redact(text).unwrap().text);
    // the mapping still maps placeholders back to values, whatever came before in it
    let mut mapping = Mapping::new();
    r.redact_with("mail bo@example.net", &mut mapping).unwrap();
    assert!(r.redact_with(text, &mut mapping).unwrap().text.starts_with(&format!("DNI {dni},")));
    assert_eq!(mapping.value_of(&dni), Some("48213067F"));
    assert_eq!(r.redact_batch_json(&[text])[0], r.redact_text_json(text));
}

#[test]
fn chat_redaction_uses_the_same_keyed_placeholders() {
    let r = keyed();
    let msgs = [Message::new("user", "my DNI is 4821"), Message::new("user", "3067F, mail ana.example@example.org")];
    let out = r.redact_messages(&msgs).unwrap();
    let email = tag("EMAIL", "ana.example@example.org", 12);
    assert_eq!(out.messages[0].parts[0], format!("my DNI is {}", tag("ES_DNI", "48213067F", 12)));
    assert_eq!(out.messages[1].parts[0], format!("{}, mail {email}", tag("ES_DNI_CONT", "48213067F", 12)));
    assert_eq!(r.redact("mail ana.example@example.org").unwrap().text, format!("mail {email}"));
    let req = r#"[{"role": "user", "content": "mail ana.example@example.org"}]"#;
    let json: serde_json::Value = serde_json::from_str(&r.redact_messages_json(req).unwrap()).unwrap();
    assert_eq!(json["placeholders"][&email]["value"], "ana.example@example.org");
    assert_eq!(json["findings"][0]["placeholder"], email.as_str());
}

#[test]
fn an_incomplete_scan_is_masked_with_a_keyed_placeholder() {
    let _stop = StopFirstRun::new();
    let out = keyed().to_builder().on_limit(LimitPolicy::Mask).build().redact(STOPPABLE).unwrap();
    assert_eq!(out.text, tag(UNSCANNED, STOPPABLE, 12));
}

#[test]
fn debug_output_does_not_show_the_key() {
    let shown = format!("{:?}", keyed().to_builder());
    assert!(!shown.contains("synthetic"), "{shown}");
    assert!(shown.contains("PlaceholderKey(..)"), "{shown}");
}

#[test]
#[should_panic(expected = "must not be empty")]
fn an_empty_placeholder_key_is_refused() {
    let _ = Redactor::builder().placeholder_key(b"");
}

#[test]
fn placeholder_lengths_outside_the_range_are_refused() {
    for digits in [0, 7, 17, 64] {
        let refused = std::panic::catch_unwind(|| Redactor::builder().placeholder_length(digits));
        assert!(refused.is_err(), "{digits} digits");
    }
    for digits in PLACEHOLDER_LENGTHS {
        assert_eq!(Redactor::builder().placeholder_length(digits).build().placeholder_length(), digits);
    }
}
