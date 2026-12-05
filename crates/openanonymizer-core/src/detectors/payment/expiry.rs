//! The expiry date of a detected card.
//!
//! A card's expiry date is cardholder data next to the number (PCI DSS lists it with the PAN). Only MM/YY or
//! MM/YYYY with a real month counts, in the same clause as a detected card number or card tail: after an expiry
//! word ("exp 11/29", "gültig bis 02/30", "有効期限は04/29") or directly after the number ("4111 1111 1111 1111
//! 09/28"). A date of its own ("Sprint 09/28", "Gültig bis 02/30 ist das Angebot") is never an expiry.

use crate::detectors::{Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::text::Text;
use std::sync::LazyLock;

static AFTER: LazyLock<Rx> = rule!("expiry.after");

/// The card types an expiry date can follow.
const CARD_TYPES: [&str; 3] = ["CARD", "CARD_UNVERIFIED", "CARD_PARTIAL"];
/// The most characters from a card's end to the end of its expiry date.
const MAX_REACH: usize = 40;

/// MM/YY expiry dates right after the card numbers among `matches` in `text` (`f`: its folded form).
pub fn card_expiry(text: &Text, f: &Text, matches: &[Match]) -> Vec<Match> {
    if !text.chars().iter().any(|&c| c == '/' || c == '-') {
        return vec![];
    }
    let mut out = vec![];
    for card in matches.iter().filter(|m| CARD_TYPES.contains(&m.kind.as_str())) {
        let Some((a, b)) = AFTER.find_anchored(f, card.end, f.len()).and_then(|m| m.group(1)) else { continue };
        if b - card.end <= MAX_REACH {
            out.push(Match::new(a, b, "CARD_EXPIRY", text.sub(a, b), Reason::Pattern));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    fn after_card(s: &str, card_end: usize) -> Vec<(usize, usize, String)> {
        let (t, f) = (Text::new(s), Text::new(&fold(s)));
        let card = Match::new(0, card_end, "CARD", "", Reason::Checksum);
        card_expiry(&t, &f, &[card]).into_iter().map(|m| (m.start, m.end, m.value)).collect()
    }

    #[test]
    fn an_expiry_word_or_the_date_right_after_the_card() {
        assert_eq!(after_card("4917 7320 5146 1285 exp 11/29", 19), [(24, 29, "11/29".into())]);
        assert_eq!(after_card("4917 7320 5146 1285 09/2028", 19), [(20, 27, "09/2028".into())]);
        assert_eq!(after_card("4917 7320 5146 1285, gültig bis 02/30", 19), [(32, 37, "02/30".into())]);
        assert_eq!(after_card("4917 7320 5146 1285 (valid thru 02 / 30)", 19), [(32, 39, "02 / 30".into())]);
    }

    #[test]
    fn not_an_expiry() {
        assert!(after_card("4917 7320 5146 1285 13/29", 19).is_empty(), "no month 13");
        assert!(after_card("4917 7320 5146 1285 and sprint 09/28", 19).is_empty(), "other words in between");
        assert!(after_card("4917 7320 5146 1285 09/28/2026", 19).is_empty(), "a full date");
    }

    #[test]
    fn only_after_a_card() {
        let (t, f) = (Text::new("ref 12345 09/28"), Text::new("ref 12345 09/28"));
        let id = Match::new(4, 9, "NATIONAL_ID", "", Reason::Checksum);
        assert!(card_expiry(&t, &f, &[id]).is_empty());
    }
}
