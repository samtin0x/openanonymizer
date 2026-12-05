//! Tests of chat requests: one placeholder mapping across messages, values split across two user messages, and
//! the JSON of a request.

use super::*;
use crate::engine::tests::redactor;

fn user(text: &str) -> Message {
    Message::new("user", text)
}

/// The redacted text of every part, in order.
fn texts(out: &ChatRedaction) -> Vec<&str> {
    out.messages.iter().flat_map(|m| m.parts.iter().map(String::as_str)).collect()
}

/// (message, part, start, end, placeholder) of every finding.
fn found(out: &ChatRedaction) -> Vec<(usize, usize, usize, usize, &str)> {
    out.findings.iter().map(|f| (f.message, f.part, f.start, f.end, f.placeholder.as_str())).collect()
}

fn json_out(r: &Redactor, req: &Value) -> Value {
    serde_json::from_str(&r.redact_messages_json(&req.to_string()).unwrap()).unwrap()
}

#[test]
fn a_value_keeps_its_placeholder_in_every_message() {
    let out = redactor()
        .redact_messages(&[
            user("mail ana.example@example.org, DNI 48213067F"),
            Message::with_parts("system", ["bo@example.net wrote to ana.example@example.org", "DNI 48213067F again"]),
        ])
        .unwrap();
    assert_eq!(texts(&out), ["mail <EMAIL_1>, DNI <ES_DNI_1>", "<EMAIL_2> wrote to <EMAIL_1>", "DNI <ES_DNI_1> again"]);
    assert_eq!(
        found(&out),
        [
            (0, 0, 5, 28, "<EMAIL_1>"),
            (0, 0, 34, 43, "<ES_DNI_1>"),
            (1, 0, 0, 14, "<EMAIL_2>"),
            (1, 0, 24, 47, "<EMAIL_1>"),
            (1, 1, 4, 13, "<ES_DNI_1>"),
        ]
    );
    assert_eq!(out.mapping.len(), 3);
    assert_eq!(out.mapping.value_of("<EMAIL_2>"), Some("bo@example.net"));
    assert_eq!((out.messages[1].role.as_str(), out.messages[1].parts.len()), ("system", 2));
}

#[test]
fn a_value_split_across_two_user_messages_is_found() {
    let out = redactor().redact_messages(&[user("my iban is DE89 3704 0044"), user("0532 0130 00 thanks")]).unwrap();
    assert_eq!(texts(&out), ["my iban is <IBAN_1>", "<IBAN_CONT_1> thanks"]);
    assert_eq!(found(&out), [(0, 0, 11, 25, "<IBAN_1>"), (1, 0, 0, 12, "<IBAN_CONT_1>")]);
    let f = &out.findings[1];
    assert_eq!((f.kind.as_str(), f.value.as_str()), ("IBAN_CONT", "DE89370400440532013000"));
    assert_eq!(out.mapping.value_of("<IBAN_1>"), out.mapping.value_of("<IBAN_CONT_1>"));
}

#[test]
fn the_pieces_join_with_a_space_unless_one_side_has_a_dot_or_hyphen() {
    let r = redactor();
    let spaced = r.redact_messages(&[user("tarjeta 4111 1111"), user("1111 1111 caduca pronto")]).unwrap();
    assert_eq!(texts(&spaced), ["tarjeta <CARD_1>", "<CARD_CONT_1> caduca pronto"]);
    let tight = r.redact_messages(&[user("ref 4111-1111-"), user("1111-1111")]).unwrap();
    assert_eq!(texts(&tight), ["ref <CARD_1>", "<CARD_CONT_1>"]);
    assert_eq!(found(&tight), [(0, 0, 4, 14, "<CARD_1>"), (1, 0, 0, 9, "<CARD_CONT_1>")]);
}

#[test]
fn only_user_texts_are_joined_and_other_roles_in_between_are_skipped() {
    let r = redactor();
    let across = r.redact_messages(&[user("DNI 4821"), Message::new("assistant", "go on"), user("3067F")]).unwrap();
    assert_eq!(texts(&across), ["DNI <ES_DNI_1>", "go on", "<ES_DNI_CONT_1>"]);
    let assistant =
        r.redact_messages(&[Message::new("assistant", "DNI 4821"), Message::new("assistant", "3067F")]).unwrap();
    assert_eq!(texts(&assistant), ["DNI 4821", "3067F"]);
    assert!(assistant.findings.is_empty());
}

#[test]
fn surrounding_whitespace_is_skipped_and_blank_texts_join_nothing() {
    let r = redactor();
    let out = r.redact_messages(&[user("DNI 4821  \n"), user("\n 3067F and later DNI 48213067F")]).unwrap();
    assert_eq!(texts(&out), ["DNI <ES_DNI_1>  \n", "\n <ES_DNI_CONT_1> and later DNI <ES_DNI_1>"]);
    assert_eq!(found(&out)[1..], [(1, 0, 2, 7, "<ES_DNI_CONT_1>"), (1, 0, 22, 31, "<ES_DNI_1>")]);
    let blank_a = r.redact_messages(&[user("   "), user("DNI 48213067F")]).unwrap();
    assert_eq!(found(&blank_a), [(1, 0, 4, 13, "<ES_DNI_1>")]);
    let blank_b = r.redact_messages(&[user("DNI 48213067F"), user("  \t")]).unwrap();
    assert_eq!(found(&blank_b), [(0, 0, 4, 13, "<ES_DNI_1>")]);
}

#[test]
fn the_boundary_window_keeps_original_offsets() {
    let long = format!("{}DNI 4821", "word ".repeat(70));
    let out = redactor().redact_messages(&[user(&long), user("3067F")]).unwrap();
    assert_eq!(found(&out), [(0, 0, 354, 358, "<ES_DNI_1>"), (1, 0, 0, 5, "<ES_DNI_CONT_1>")]);
}

#[test]
fn offsets_are_code_points() {
    let out = redactor()
        .redact_messages(&[
            user("\u{c9}crivez \u{e0} \u{e9}.ana@example.org \u{2014} DNI 4821"),
            user("3067F \u{2713}"),
        ])
        .unwrap();
    assert_eq!(texts(&out), ["\u{c9}crivez \u{e0} <EMAIL_1> \u{2014} DNI <ES_DNI_1>", "<ES_DNI_CONT_1> \u{2713}"]);
    assert_eq!(found(&out)[1], (0, 0, 34, 38, "<ES_DNI_1>"));
}

#[test]
fn cross_message_off_analyses_each_text_alone() {
    let r = redactor().to_builder().cross_message(false).build();
    assert!(!r.cross_message());
    let out = r.redact_messages(&[user("DNI 4821"), user("3067F")]).unwrap();
    assert_eq!(texts(&out), ["DNI 4821", "3067F"]);
}

#[test]
fn a_junction_replaces_the_spans_it_overlaps() {
    let span = |start, end, kind: &str| Span { start, end, kind: kind.into(), value: "v".into() };
    let mut a = vec![span(0, 3, "KEEP_A"), span(6, 10, "INSIDE")];
    let mut b = vec![span(0, 3, "INSIDE_B"), span(9, 12, "KEEP_B")];
    redactor().junction("id: DNI 4821", "3067F", &mut a, &mut b, crate::engine::tests::today().into()).unwrap();
    let kinds = |ss: &[Span]| ss.iter().map(|s| (s.start, s.end, s.kind.clone())).collect::<Vec<_>>();
    assert_eq!(kinds(&a), [(0, 3, "KEEP_A".into()), (8, 12, "ES_DNI".into())]);
    assert_eq!(kinds(&b), [(9, 12, "KEEP_B".into()), (0, 5, "ES_DNI_CONT".into())]);
    assert_eq!(a[1].value, "48213067F");
}

#[test]
fn a_request_without_texts_gives_nothing() {
    let out = redactor().redact_messages(&[]).unwrap();
    assert!(out.messages.is_empty() && out.findings.is_empty() && out.mapping.is_empty());
    let out = redactor().redact_messages(&[Message::with_parts("user", Vec::<String>::new())]).unwrap();
    assert_eq!(out.messages, [Message::with_parts("user", Vec::<String>::new())]);
}

// ---- JSON -----------------------------------------------------------------------------------------------------

#[test]
fn json_keeps_every_other_field_and_part() {
    let req = json!([
        {"role": "user", "content": "mail ana.example@example.org", "name": "ana"},
        {"role": "system", "content": [
            {"type": "text", "text": "bo@example.net wrote"},
            {"type": "image_url", "image_url": {"url": "https://example.org/a.png"}},
            {"type": "text", "text": "to ana.example@example.org", "cache": true},
        ]},
        {"role": "assistant", "content": null, "tool_calls": [{"id": "c1"}]},
        {"role": "tool", "content": "nothing here"},
    ]);
    let out = json_out(&redactor(), &req);
    assert_eq!(
        out["messages"],
        json!([
            {"role": "user", "content": "mail <EMAIL_1>", "name": "ana"},
            {"role": "system", "content": [
                {"type": "text", "text": "<EMAIL_2> wrote"},
                {"type": "image_url", "image_url": {"url": "https://example.org/a.png"}},
                {"type": "text", "text": "to <EMAIL_1>", "cache": true},
            ]},
            {"role": "assistant", "content": null, "tool_calls": [{"id": "c1"}]},
            {"role": "tool", "content": "nothing here"},
        ])
    );
    let parts: Vec<&Value> = out["findings"].as_array().unwrap().iter().map(|f| &f["part"]).collect();
    assert_eq!(parts, [&Value::Null, &json!(0), &json!(2)], "part indices count the non-text parts");
    assert_eq!(out["texts"], 4);
    let keys: Vec<&str> = out.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["messages", "findings", "placeholders", "texts", "complete"]);
}

#[test]
fn json_keeps_numbers_as_written() {
    let req = r#"[{"role": "user", "content": "hi", "seed": 12345678901234567890123, "n": 1e3, "t": 0.10}]"#;
    let out = redactor().redact_messages_json(req).unwrap();
    // every digit is kept; serde_json writes an exponent with its sign, never as a float
    assert!(out.contains(r#""seed":12345678901234567890123,"n":1e+3,"t":0.10}"#), "{out}");
}

#[test]
fn json_findings_carry_code_point_and_byte_offsets() {
    let req = json!([{"role": "user", "content": "\u{e9}t\u{e9} DNI 4821"}, {"role": "user", "content": "3067F"}]);
    let out = json_out(&redactor(), &req);
    assert_eq!(
        out["findings"],
        json!([
            {"message": 0, "part": null, "start": 8, "end": 12, "byte_start": 10, "byte_end": 14,
             "placeholder": "<ES_DNI_1>"},
            {"message": 1, "part": null, "start": 0, "end": 5, "byte_start": 0, "byte_end": 5,
             "placeholder": "<ES_DNI_CONT_1>"},
        ])
    );
    let table = out["placeholders"].as_object().unwrap();
    assert_eq!(table.keys().collect::<Vec<_>>(), ["<ES_DNI_1>", "<ES_DNI_CONT_1>"], "first-seen order");
    assert_eq!(table["<ES_DNI_CONT_1>"], json!({"type": "ES_DNI_CONT", "value": "48213067F"}));
}

#[test]
fn json_joins_only_user_texts_and_reads_the_role_exactly() {
    let r = redactor();
    let req = json!([{"role": "User", "content": "DNI 4821"}, {"role": "user", "content": "3067F"}]);
    assert!(json_out(&r, &req)["findings"].as_array().unwrap().is_empty());
    let req =
        json!([{"role": "user", "content": [{"type": "text", "text": "DNI 4821"}, {"type": "text", "text": "3067F"}]}]);
    let out = json_out(&r, &req);
    assert_eq!(out["messages"][0]["content"][1]["text"], "<ES_DNI_CONT_1>", "parts of one message are joined");
}

#[test]
fn json_rejects_what_is_not_a_list_of_message_objects() {
    let r = redactor();
    for bad in ["", "{\"role\": \"user\"}", "[1]", "[{\"role\": \"user\", \"content\": \"a\"}, \"b\"]", "[{]"] {
        assert!(matches!(r.redact_messages_json(bad), Err(Error::Request { .. })), "{bad:?}");
    }
    let e = r.redact_messages_json("[{}, 2]").unwrap_err();
    assert_eq!(e.to_string(), "chat request: message 1 is not an object");
    assert_eq!(
        r.redact_messages_json("[]").unwrap(),
        r#"{"messages":[],"findings":[],"placeholders":{},"texts":0,"complete":true}"#
    );
}

#[test]
fn json_and_typed_requests_agree() {
    let r = redactor();
    let typed = r.redact_messages(&[user("my iban is DE89 3704 0044"), user("0532 0130 00 thanks")]).unwrap();
    let req = json!([{"role": "user", "content": "my iban is DE89 3704 0044"}, {"role": "user", "content": "0532 0130 00 thanks"}]);
    let out = json_out(&r, &req);
    for (k, t) in texts(&typed).iter().enumerate() {
        assert_eq!(out["messages"][k]["content"], *t);
    }
    let phs: Vec<&str> =
        out["findings"].as_array().unwrap().iter().map(|f| f["placeholder"].as_str().unwrap()).collect();
    assert_eq!(phs, typed.findings.iter().map(|f| f.placeholder.as_str()).collect::<Vec<_>>());
}
