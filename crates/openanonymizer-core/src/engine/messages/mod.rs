//! Chat requests: one placeholder mapping for every message, and identifiers split across two user messages.
//!
//! A chat request is a list of messages, each with a role and one or more text parts. Every text is analysed on
//! its own; then each pair of consecutive user texts is analysed once more across the boundary between them, so a
//! value typed in two messages ("my IBAN is DE89 3704 0044" / "0532 0130 00") is still found. Its first piece
//! keeps the value's type, the piece in the later message gets the type with a `_CONT` suffix. Placeholders come
//! from one [`Mapping`], numbered in text order, so a value gets the same placeholder in every message.
use super::mapping::{apply, Naming};
use super::{map_texts, unscanned, LimitPolicy, Mapping, Redactor};
use crate::detectors::Match;
use crate::error::Error;
use crate::surrogate::SURROGATE_VERSION;
use crate::text::chars::is_space;
use crate::text::Text;
use openanonymizer_stdnum::Date as Ymd;
use serde_json::{json, Map, Value};

/// How far (code points) the boundary analysis looks into each of the two texts.
const JUNCTION_WINDOW: usize = 200;

/// The type suffix of the piece of a split value that lies in the later message.
const CONTINUATION: &str = "_CONT";

/// One message of a chat request: its role and its text parts.
///
/// ```
/// use openanonymizer_core::Message;
///
/// let m = Message::new("user", "my DNI is 48213067F");
/// assert_eq!((m.role.as_str(), m.parts.len()), ("user", 1));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Who wrote it: `user`, `assistant`, `system`, `tool`, ... Only texts of `user` messages are joined across
    /// message boundaries.
    pub role: String,
    /// The text parts, in order. Plain string content is one part.
    pub parts: Vec<String>,
}

impl Message {
    /// A message with one text part.
    pub fn new(role: impl Into<String>, text: impl Into<String>) -> Message {
        Message { role: role.into(), parts: vec![text.into()] }
    }

    /// A message with several text parts.
    pub fn with_parts<S: Into<String>>(role: impl Into<String>, parts: impl IntoIterator<Item = S>) -> Message {
        Message { role: role.into(), parts: parts.into_iter().map(Into::into).collect() }
    }
}

/// The result of [`Redactor::redact_messages`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ChatRedaction {
    /// The messages with every finding replaced by its placeholder; same roles, same number of parts.
    pub messages: Vec<Message>,
    /// The findings, in text order and by start within a text.
    pub findings: Vec<Finding>,
    /// The placeholders of the whole request.
    pub mapping: Mapping,
    /// Whether every text was scanned to the end (see [`Analysis::complete`](crate::Analysis::complete)). Under
    /// [`LimitPolicy::Mask`] a text whose scan stopped early is replaced as a whole by an `UNSCANNED` placeholder.
    pub complete: bool,
}

/// One replaced span of a chat request.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Finding {
    /// The index of the message.
    pub message: usize,
    /// The index of the text part within the message.
    pub part: usize,
    /// Start offset (code points) in the original part.
    pub start: usize,
    /// End offset (code points, exclusive) in the original part.
    pub end: usize,
    /// The entity type; `<TYPE>_CONT` for the piece of a split value in the later message.
    pub kind: String,
    /// The normalised value (the whole value for both pieces of a split one).
    pub value: String,
    /// The placeholder that replaced the span, or in surrogate mode the surrogate as written there.
    pub placeholder: String,
}

/// One text of a request, with where it came from.
struct ChatText<'a> {
    message: usize,
    /// The index of the part: in `Message::parts`, or in the content array of a JSON message (None for string
    /// content).
    part: Option<usize>,
    user: bool,
    text: &'a str,
}

/// A span to replace, ordered by start, end, type and value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    start: usize,
    end: usize,
    kind: String,
    value: String,
}

impl From<Match> for Span {
    fn from(m: Match) -> Span {
        Span { start: m.start, end: m.end, kind: m.kind, value: m.value }
    }
}

/// Add to each text's spans the `PERSON` spans it gets from the names found in the other texts.
fn carry_names(texts: &[&str], spans: &mut [Vec<Span>]) {
    use crate::detectors::person::{across_texts, Found, PERSON};
    let found: Vec<Vec<Found<'_>>> = spans
        .iter()
        .map(|ss| ss.iter().map(|s| Found { start: s.start, end: s.end, kind: &s.kind, value: &s.value }).collect())
        .collect();
    let carried = across_texts(texts, &found);
    for c in carried {
        spans[c.text].push(Span { start: c.start, end: c.end, kind: PERSON.to_owned(), value: c.value });
    }
}

/// A replaced span of text `text` (an index into the request's texts), with its type, mapping entry and what
/// replaced it.
struct Replaced {
    text: usize,
    start: usize,
    end: usize,
    kind: String,
    entry: usize,
    replacement: String,
}

/// The redaction of a request's texts: the new text of each text that had a finding, and the findings.
struct Redacted {
    texts: Vec<Option<String>>,
    replaced: Vec<Replaced>,
    mapping: Mapping,
    complete: bool,
}

impl Redactor {
    /// Redact a whole chat request with one placeholder mapping, so a value keeps its placeholder in every message,
    /// and (unless [`cross_message`](crate::RedactorBuilder::cross_message) is off) find values split across two
    /// consecutive user messages.
    ///
    /// ```
    /// use openanonymizer_core::{Message, Redactor};
    ///
    /// let r = Redactor::new();
    /// let out = r.redact_messages(&[
    ///     Message::new("user", "write to ana.example@example.org"),
    ///     Message::new("assistant", "I will write to ana.example@example.org"),
    /// ])?;
    /// assert_eq!(out.messages[0].parts[0], "write to <EMAIL_1>");
    /// assert_eq!(out.messages[1].parts[0], "I will write to <EMAIL_1>");
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InputTooLarge`] when the texts of all messages together are longer than
    /// [`max_input_bytes`](crate::RedactorBuilder::max_input_bytes); [`Error::Incomplete`] when the scan of a text
    /// stopped early and the policy is [`LimitPolicy::Refuse`].
    pub fn redact_messages(&self, messages: &[Message]) -> Result<ChatRedaction, Error> {
        self.check_size(messages.iter().flat_map(|m| &m.parts).map(String::len).sum())?;
        let today = self.today_now()?.ymd();
        let texts: Vec<ChatText<'_>> = messages
            .iter()
            .enumerate()
            .flat_map(|(i, m)| {
                m.parts.iter().enumerate().map(move |(j, p)| ChatText {
                    message: i,
                    part: Some(j),
                    user: m.role == "user",
                    text: p,
                })
            })
            .collect();
        let red = self.redact_texts(&texts, today)?;
        let mut out = messages.to_vec();
        for (t, new) in texts.iter().zip(red.texts) {
            if let (Some(new), Some(j)) = (new, t.part) {
                out[t.message].parts[j] = new;
            }
        }
        let findings = red
            .replaced
            .iter()
            .map(|r| {
                let t = &texts[r.text];
                Finding {
                    message: t.message,
                    part: t.part.unwrap_or(0),
                    start: r.start,
                    end: r.end,
                    kind: r.kind.clone(),
                    value: red.mapping.entry_at(r.entry).value.to_owned(),
                    placeholder: r.replacement.clone(),
                }
            })
            .collect();
        Ok(ChatRedaction { messages: out, findings, mapping: red.mapping, complete: red.complete })
    }

    /// [`Redactor::redact_messages`] on a JSON chat request: an array of message objects as chat APIs take them,
    /// `{"role": ..., "content": ...}` with string content or an array of content parts (a part with a `"text"`
    /// string is redacted, any other part is kept). Every other field is kept as it is, unscanned, and does not
    /// count against `complete`: tool-call arguments, nested tool results and object-valued content pass through
    /// in clear (docs/security.md, "Chat requests").
    ///
    /// Returns `{"messages": [...], "findings": [...], "placeholders": {...}, "texts": n, "complete": bool}`: the
    /// redacted messages, one finding per replaced span (`message`, `part` (null for string content), `start` /
    /// `end` in code points and `byte_start` / `byte_end` in UTF-8 bytes of the original text, `placeholder`), the
    /// placeholder table in first-seen order (`{"<EMAIL_1>": {"type": "EMAIL", "value": ...}}`), the number of
    /// texts analysed and [`ChatRedaction::complete`]. In surrogate mode each finding has its `type` and a
    /// `replacement` (the surrogate as written there) instead of a `placeholder`, the table is `"replacements"`,
    /// keyed by the surrogates as generated, and the result ends with `"surrogate_version"`. The output is the
    /// same, byte for byte, in every binding.
    ///
    /// ```
    /// use openanonymizer_core::Redactor;
    ///
    /// let req = r#"[{"role": "user", "content": "DNI 4821"}, {"role": "user", "content": "3067F"}]"#;
    /// let out: serde_json::Value = serde_json::from_str(&Redactor::new().redact_messages_json(req)?).unwrap();
    /// assert_eq!(out["messages"][0]["content"], "DNI <ES_DNI_1>");
    /// assert_eq!(out["messages"][1]["content"], "<ES_DNI_CONT_1>");
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InputTooLarge`] when `request` is longer than
    /// [`max_input_bytes`](crate::RedactorBuilder::max_input_bytes); [`Error::Request`] when it is not JSON, not
    /// an array, or holds a message that is not an object; [`Error::Incomplete`] as [`Redactor::redact_messages`].
    pub fn redact_messages_json(&self, request: &str) -> Result<String, Error> {
        self.check_size(request.len())?;
        let today = self.today_now()?.ymd();
        let messages: Value = serde_json::from_str(request).map_err(|e| Error::Request { message: e.to_string() })?;
        let Value::Array(messages) = messages else {
            return Err(Error::Request { message: "expected an array of messages".into() });
        };
        let texts = json_texts(&messages)?;
        let red = self.redact_texts(&texts, today)?;
        let mut out = messages.clone();
        for (t, new) in texts.iter().zip(red.texts) {
            if let Some(new) = new {
                let content = &mut out[t.message]["content"];
                match t.part {
                    None => *content = Value::String(new),
                    Some(j) => content[j]["text"] = Value::String(new),
                }
            }
        }
        let bytes: Vec<Text> = texts.iter().map(|t| Text::new(t.text)).collect();
        let surrogate = self.replace == crate::Replace::Surrogate;
        let findings: Vec<Value> = red
            .replaced
            .iter()
            .map(|r| {
                let t = &texts[r.text];
                let mut f = json!({
                    "message": t.message,
                    "part": t.part,
                    "start": r.start,
                    "end": r.end,
                    "byte_start": bytes[r.text].byte(r.start),
                    "byte_end": bytes[r.text].byte(r.end),
                });
                if surrogate {
                    f["type"] = json!(r.kind);
                    f["replacement"] = json!(r.replacement);
                } else {
                    f["placeholder"] = json!(r.replacement);
                }
                f
            })
            .collect();
        let table: Map<String, Value> =
            red.mapping.iter().map(|e| (e.placeholder.to_owned(), json!({"type": e.kind, "value": e.value}))).collect();
        let mut res = json!({
            "messages": out,
            "findings": findings,
            (if surrogate { "replacements" } else { "placeholders" }): table,
            "texts": texts.len(),
            "complete": red.complete,
        });
        if surrogate {
            res["surrogate_version"] = json!(SURROGATE_VERSION);
        }
        Ok(res.to_string())
    }

    /// Analyse every text, join consecutive user texts, then replace the spans with placeholders of one mapping.
    fn redact_texts(&self, texts: &[ChatText<'_>], today: Ymd) -> Result<Redacted, Error> {
        let strs: Vec<&str> = texts.iter().map(|t| t.text).collect();
        let scanned: Vec<Result<(Vec<Span>, bool), Error>> = map_texts(&strs, |t| {
            let (ms, complete) = self.scan(t, today)?;
            Ok((ms.into_iter().map(Span::from).collect(), complete))
        });
        let scanned = scanned.into_iter().collect::<Result<Vec<_>, _>>()?;
        let (mut spans, mut complete): (Vec<Vec<Span>>, Vec<bool>) = scanned.into_iter().unzip();
        if self.cross_message {
            let users: Vec<usize> = (0..texts.len()).filter(|&k| texts[k].user).collect();
            for w in users.windows(2) {
                let (head, tail) = spans.split_at_mut(w[1]);
                if !self.junction(texts[w[0]].text, texts[w[1]].text, &mut head[w[0]], &mut tail[0], today)? {
                    // a value across the boundary may have been missed: both sides are unscanned
                    complete[w[0]] = false;
                    complete[w[1]] = false;
                }
            }
        }
        let all_complete = complete.iter().all(|&c| c);
        if !all_complete {
            match self.on_limit {
                LimitPolicy::Refuse => return Err(Error::Incomplete),
                LimitPolicy::Mask => {
                    for (k, _) in complete.iter().enumerate().filter(|(_, &c)| !c) {
                        spans[k] = vec![Span::from(unscanned(texts[k].text))];
                    }
                }
                LimitPolicy::Report => {}
            }
        }
        if self.categories.names && texts.len() > 1 {
            // a name found in one text is masked in every other text of the request too
            carry_names(&strs, &mut spans);
        }
        let (texts, replaced, mapping) = self.replace_spans(texts, spans)?;
        Ok(Redacted { texts, replaced, mapping, complete: all_complete })
    }

    /// Replace the spans of every text with entries of one new mapping: the new text of each text with a span,
    /// what replaced each span, and the mapping.
    #[allow(clippy::type_complexity, reason = "the three parts of a redaction, taken apart at once by the caller")]
    fn replace_spans(
        &self,
        texts: &[ChatText<'_>],
        spans: Vec<Vec<Span>>,
    ) -> Result<(Vec<Option<String>>, Vec<Replaced>, Mapping), Error> {
        let mut mapping = Mapping::new();
        let naming = self.naming(&mut mapping)?;
        if matches!(naming, Naming::Surrogate(_)) {
            mapping.note_originals(spans.iter().flatten().map(|s| (s.kind.as_str(), s.value.as_str())));
        }
        let mut redacted = Vec::with_capacity(texts.len());
        let mut replaced = vec![];
        for (k, (t, mut ss)) in texts.iter().zip(spans).enumerate() {
            if ss.is_empty() {
                redacted.push(None);
                continue;
            }
            ss.sort();
            let text = Text::new(t.text);
            let written: Vec<(usize, String)> = ss
                .iter()
                .map(|s| {
                    let entry = mapping.intern(&s.kind, &s.value, naming);
                    (entry, mapping.written(entry, &s.kind, text.sub(s.start, s.end)))
                })
                .collect();
            let mut reps: Vec<(usize, usize, &str)> =
                ss.iter().zip(&written).map(|(s, (_, w))| (s.start, s.end, w.as_str())).collect();
            redacted.push(Some(apply(&text, &mut reps)));
            replaced.extend(ss.into_iter().zip(written).map(|(s, (entry, replacement))| Replaced {
                text: k,
                start: s.start,
                end: s.end,
                kind: s.kind,
                entry,
                replacement,
            }));
        }
        Ok((redacted, replaced, mapping))
    }

    /// Find a value that starts at the end of user text `a` and continues at the start of the next user text `b`,
    /// and replace the spans it overlaps: the piece in `a` keeps the type, the piece in `b` is `<TYPE>_CONT`.
    /// Returns whether the scan of the joined window was complete.
    fn junction(
        &self,
        a: &str,
        b: &str,
        a_spans: &mut Vec<Span>,
        b_spans: &mut Vec<Span>,
        today: Ymd,
    ) -> Result<bool, Error> {
        let (a, b) = (Text::new(a), Text::new(b));
        let a_end = a.len() - a.chars().iter().rev().take_while(|&&c| is_space(c)).count();
        let b_off = b.chars().iter().take_while(|&&c| is_space(c)).count();
        if a_end == 0 || b_off == b.len() {
            return Ok(true);
        }
        let tail_start = a_end.saturating_sub(JUNCTION_WINDOW);
        let left = a.sub(tail_start, a_end);
        let head = b.sub(b_off, b_off + JUNCTION_WINDOW);
        let joins_tight = |c: char| c == '.' || c == '-';
        let tight = joins_tight(a.ch(a_end - 1)) || joins_tight(b.ch(b_off));
        let glue = if tight { "" } else { " " };
        let cut = a_end - tail_start;
        let joined = [left, glue, head].concat();
        let (found, complete) = self.scan(&joined, today)?;
        for m in found {
            if !(m.start < cut && m.end > cut + glue.len()) {
                continue;
            }
            let (sa, sb) = (tail_start + m.start, a_end);
            let ea = b_off + (m.end - cut - glue.len());
            a_spans.retain(|s| s.end <= sa || s.start >= sb);
            a_spans.push(Span { start: sa, end: sb, kind: m.kind.clone(), value: m.value.clone() });
            b_spans.retain(|s| s.start >= ea);
            b_spans.push(Span { start: b_off, end: ea, kind: m.kind + CONTINUATION, value: m.value });
        }
        Ok(complete)
    }
}

/// The texts of a JSON chat request: string content, and the `"text"` strings of content-part objects.
fn json_texts(messages: &[Value]) -> Result<Vec<ChatText<'_>>, Error> {
    let mut texts = vec![];
    for (i, msg) in messages.iter().enumerate() {
        let Value::Object(msg) = msg else {
            return Err(Error::Request { message: format!("message {i} is not an object") });
        };
        let user = msg.get("role").and_then(Value::as_str) == Some("user");
        match msg.get("content") {
            Some(Value::String(s)) => texts.push(ChatText { message: i, part: None, user, text: s }),
            Some(Value::Array(parts)) => {
                for (j, p) in parts.iter().enumerate() {
                    if let Some(s) = p.as_object().and_then(|p| p.get("text")).and_then(Value::as_str) {
                        texts.push(ChatText { message: i, part: Some(j), user, text: s });
                    }
                }
            }
            _ => {}
        }
    }
    Ok(texts)
}

#[cfg(test)]
mod tests;
