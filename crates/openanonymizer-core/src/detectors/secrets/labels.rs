//! Secret labels: the label word before a value, a label after it and keywords near it.

use crate::detectors::secrets::LazyRx;
use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars;
use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

static LABEL: LazyRx = rule!("secrets.label");
static NEG_ONLY: LazyRx = rule!("secrets.neg_only");
static IDENT: LazyRx = rule!("secrets.ident");
static GAP_BAD: LazyRx = rule!("secrets.gap_bad");
static AFTER: LazyRx = rule!("secrets.after");
static ID_POS: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("secrets.id_pos"));
static ID_NEG: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("secrets.id_neg"));

/// What a label before a value says about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LabelKind {
    /// It names a secret (`api_key`, `client_secret`, "token").
    Secret,
    /// It names a value that is public by design (`publishable_key`, `anon_key`) or no secret at all (a URL).
    NotSecret,
}

/// The kind of an identifier used as a key (`stripeApiKey`, `SUPABASE_ANON_KEY`), from its words.
fn ident_kind(word: &str) -> Option<LabelKind> {
    // split camelCase into words: "_" between a lower-case letter or digit and an upper-case letter
    let w: Vec<char> = word.chars().collect();
    let mut s = String::new();
    for (i, &c) in w.iter().enumerate() {
        if i > 0 && (w[i - 1].is_ascii_lowercase() || w[i - 1].is_ascii_digit()) && c.is_ascii_uppercase() {
            s.push('_');
        }
        s.push(c);
    }
    let parts: Vec<String> = s.split(['_', '.', '-']).filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
    if parts.is_empty() {
        return None;
    }
    if parts.iter().any(|p| matches!(p.as_str(), "public" | "publishable" | "anon" | "pub")) {
        return Some(LabelKind::NotSecret);
    }
    let last = parts.last().map_or("", String::as_str);
    if ID_NEG.contains(last) && !((last == "url" || last == "uri") && parts.iter().any(|p| p == "webhook")) {
        return Some(LabelKind::NotSecret);
    }
    let joined: String = parts.concat();
    if parts.iter().any(|p| ID_POS.contains(p.as_str())) || joined.contains("apikey") || joined.contains("accesskey") {
        return Some(LabelKind::Secret);
    }
    None
}

/// The kind of the nearest label before the value at `start`, on its line (or the line above when the value opens
/// its line) and at most 90 characters back; None without a label, or when a label naming a secret is cut off
/// from the value by a gap that ends the field.
pub(crate) fn label(text: &Text, folded: &Text, start: usize) -> Option<LabelKind> {
    let window = 90usize;
    let mut ls = text.line_start(start);
    if ls > 0 && text.slice(ls, start).iter().all(|&c| chars::is_space(c)) {
        // value opens its line: the label is on the line above
        ls = text.line_start(ls - 1);
    }
    let a = ls.max(start.saturating_sub(window));
    // the end of the nearest label so far (None: no label yet)
    let mut best_end: Option<usize> = None;
    let mut kind = None;
    for m in IDENT.find_all(text, a, start) {
        if m.end >= start {
            continue;
        }
        if let Some(k) = ident_kind(text.sub(m.start, m.end)) {
            if best_end.is_none_or(|e| m.end > e) {
                best_end = Some(m.end);
                kind = Some(k);
            }
        }
    }
    for m in LABEL.find_all(folded, a, start) {
        let w = Text::new(folded.sub(m.start, m.end));
        let k = if NEG_ONLY.find_anchored(&w, 0, w.len()).is_some() { LabelKind::NotSecret } else { LabelKind::Secret };
        if best_end.is_none_or(|e| m.end > e) || (best_end == Some(m.end) && k == LabelKind::Secret && kind.is_none()) {
            best_end = Some(m.end);
            kind = Some(k);
        }
    }
    let gap_start = best_end.unwrap_or(0);
    if kind == Some(LabelKind::Secret) && GAP_BAD.find(text, gap_start, start).is_some() {
        return None;
    }
    kind
}

pub(crate) fn label_after(folded: &Text, end: usize) -> bool {
    AFTER.find_anchored(folded, end, folded.len()).is_some()
}

pub(crate) fn kw_near(folded: &Text, start: usize, end: usize, kw: &Rx) -> bool {
    let window = 120usize;
    kw.find(folded, start.saturating_sub(window), (end + 40).min(folded.len())).is_some()
}
