//! Vetoes on the category finders' values (`rules/veto.toml`): a round quantity ("16800000 automobilisti"), a
//! reference code with a date inside taken for a secret ("PWD-RST-2024-06-12-0041"), and a platform name, a field
//! key or a client's User-Agent taken for a username.
use crate::detectors::Match;
use crate::matching::Rx;
use crate::rules;
use crate::text::chars::is_decimal;
use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Digits with spaces, dots, commas or apostrophes only.
static DIGITS_ONLY: LazyLock<Rx> = crate::rule!("veto.digits_only");
static ISO_DATE: LazyLock<Rx> = crate::rule!("veto.iso_date");
/// The names of social and messaging platforms.
static PLATFORM_NAMES: LazyLock<HashSet<String>> = LazyLock::new(|| rules::set("veto.platform_names"));
/// "User-Agent:" right before the value.
static USER_AGENT: LazyLock<Rx> = crate::rule!("veto.user_agent");
/// Lower-case words joined by `_`.
static FIELD_KEY: LazyLock<Rx> = crate::rule!("veto.field_key");
/// A chat timestamp or speaker bracket right before the value (`[22:14] `, `<x> `).
static SPEAKER_END: LazyLock<Rx> = crate::rule!("veto.speaker_end");
/// Spaces and then `:` or `=`.
static KEY_SEPARATOR: LazyLock<Rx> = crate::rule!("veto.key_sep");

/// Whether a category finder's match `m` of `text` is no personal value.
pub(super) fn vetoed(text: &Text, m: &Match) -> bool {
    let v = text.sub(m.start, m.end);
    if round_quantity(v) {
        return true;
    }
    if m.kind.starts_with("SECRET") && ISO_DATE.is_match_str(v) {
        return true;
    }
    m.kind == "USERNAME" && not_a_username(text, m, v)
}

/// Seven or more digits ending in 0000, with nothing but digit separators.
fn round_quantity(v: &str) -> bool {
    let digits: String = v.chars().filter(|&c| is_decimal(c)).collect();
    digits.chars().count() >= 7 && digits.ends_with("0000") && DIGITS_ONLY.is_full_match(v)
}

/// A platform name, a client's software, or a field key ("`post_type`: public") taken for a username.
fn not_a_username(text: &Text, m: &Match, v: &str) -> bool {
    if PLATFORM_NAMES.contains(v.to_lowercase().trim_start_matches('@')) {
        return true;
    }
    if USER_AGENT.find(text, m.start.saturating_sub(20), m.start).is_some() {
        return true;
    }
    // a field key: lower-case words joined by "_", then ":" or "=", with no chat timestamp or speaker bracket
    // before it ("[22:14] fatima_cavallo: ..." is a speaker)
    if !FIELD_KEY.is_full_match(v) || SPEAKER_END.find(text, m.start.saturating_sub(3), m.start).is_some() {
        return false;
    }
    let next = text.sub(m.end, m.end + 1);
    let line_start = m.start == 0 || text.ch(m.start - 1) == '\n';
    next == ":" || next == "=" || (line_start && KEY_SEPARATOR.find_anchored(text, m.end, m.end + 3).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::Reason;

    fn veto(s: &str, a: usize, b: usize, kind: &str) -> bool {
        vetoed(&Text::new(s), &Match::new(a, b, kind, "", Reason::Context))
    }

    #[test]
    fn round_numbers_and_dated_secrets() {
        let s = "8372910000 | 83729100 | 2026-01-15-Zq8rT2mW | Zq8rT2mWx9LkP4vN";
        assert!(veto(s, 0, 10, "NATIONAL_ID"), "7+ digits ending in 0000");
        assert!(!veto(s, 13, 21, "NATIONAL_ID"), "ends in 00 only");
        assert!(veto(s, 24, 43, "SECRET"), "a secret holding an ISO date");
        assert!(!veto(s, 24, 43, "NATIONAL_ID"), "the date rule is for secrets only");
        assert!(!veto(s, 46, 62, "SECRET"));
    }

    #[test]
    fn platform_names_and_user_agents_are_not_usernames() {
        assert!(veto("on @Instagram now", 3, 13, "USERNAME"));
        assert!(veto("User-Agent: curl8x", 12, 18, "USERNAME"));
        assert!(!veto("on @ilse_v now", 3, 10, "USERNAME"));
    }

    #[test]
    fn a_field_key_is_not_a_username() {
        assert!(veto("post_type: public", 0, 9, "USERNAME"));
        assert!(veto("x\npost_type = 1", 2, 11, "USERNAME"), "spaces before the separator at a line start");
        assert!(!veto("x\npost_type   = 1", 2, 11, "USERNAME"), "the separator within three characters");
        assert!(!veto("[22:14] fatima_cav: hi", 8, 18, "USERNAME"), "a chat speaker");
        assert!(veto("ask anna_berg: hi", 4, 13, "USERNAME"));
        assert!(!veto("by anna_berg today", 3, 12, "USERNAME"), "no separator after it");
    }
}
