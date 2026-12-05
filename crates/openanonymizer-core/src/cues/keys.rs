//! Field keys: `snake_case` and `camelCase` identifiers read as cue words (`passport_no`, `taxId`).

use crate::cues::weak::UPPER_ONLY;
use crate::cues::{Cue, Cues};
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use openanonymizer_stdnum::Date;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

static KEY: LazyLock<Rx> = rule!("cues.key");
static KEY_NOT_VALUE: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("cues.key_not_value"));

fn key_words(tok: &[char]) -> (String, Vec<usize>) {
    let mut out: Vec<char> = vec![];
    let mut idx = vec![];
    for (i, &ch) in tok.iter().enumerate() {
        if i > 0
            && chars::is_upper(ch)
            && (chars::is_lower(tok[i - 1])
                || chars::is_digit(tok[i - 1])
                || chars::is_upper(tok[i - 1]) && i + 1 < tok.len() && chars::is_lower(tok[i + 1]))
        {
            out.push(' ');
            idx.push(i);
        }
        out.push(if ch == '_' { ' ' } else { ch });
        idx.push(i);
    }
    let joined: String = out.iter().collect();
    let short: Vec<String> = joined
        .split(' ')
        .map(|w| {
            let n = w.chars().count();
            if (2..=3).contains(&n) && chars::all_alphabetic(w.chars()) && !UPPER_ONLY.contains(&w.to_lowercase()) {
                w.to_uppercase()
            } else {
                w.to_string()
            }
        })
        .collect();
    (short.join(" "), idx)
}

fn key_cue(tok: &[char], today: Date) -> Option<(usize, usize, Option<Arc<str>>)> {
    let (words, idx) = key_words(tok);
    if !tok.contains(&'_') && words.split(' ').next().unwrap_or("").chars().count() < 2 {
        return None;
    }
    let sub = Cues::new(&Text::new(&format!("{words}:")), today, false);
    let Cue { start: s, end: e, kind } = sub.items.last()?.clone();
    let wc: Vec<char> = words.chars().collect();
    let rest_s: String = crate::text::slice_clamped(&wc, e, wc.len()).iter().collect();
    let rest_low = rest_s.to_lowercase();
    let rest: Vec<&str> = crate::util::split_ws(&rest_low);
    let k = if rest.last().is_some_and(|w| KEY_NOT_VALUE.contains(*w)) { None } else { Some(kind) };
    Some((idx[s], idx[e - 1] + 1, k))
}

/// A field-key cue: (match start, match end, key start, key end, kind; None for a key that names no value).
type KeyCue = (usize, usize, usize, usize, Option<Arc<str>>);

pub(crate) fn key_cues(text: &Text, today: Date) -> Vec<KeyCue> {
    let mut out = vec![];
    for m in KEY.find_all(text, 0, text.len()) {
        if let Some((s, e, kind)) = key_cue(text.slice(m.start, m.end), today) {
            out.push((m.start, m.end, m.start + s, m.start + e, kind));
        }
    }
    out
}
