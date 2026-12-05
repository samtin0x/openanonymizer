//! Online contact handles (`PROFILE_URL`, USERNAME); e-mail addresses are the e-mail finder's.
//!
//! - `PROFILE_URL`: a URL on a social, professional or code platform whose path names one account
//!   (`linkedin.com/in/<x>`, `github.com/<user>`, `tiktok.com/@<user>`, any `https://<host>/@<user>` ...), after
//!   the platforms' public profile URL schemes. The platforms' own pages are excluded by reserved first path
//!   segments, and a brand's own account ("follow us", "our page") stays.
//! - USERNAME: a handle after a username label (`username:`, JSON `"login":`, Benutzername, 用户名, a platform name,
//!   a marketplace or moderation role), an @handle in running text, a table column named like a username, a
//!   handle next to a person's name in brackets, a chat speaker, and a bare letters-and-digits handle. Generic
//!   system accounts (admin, root, noreply ...) stay.
//!
//! The patterns and word lists are in `rules/contact.toml`.
use crate::cues::Cues;
use crate::detectors::{Detector, GrowingSpans, Match, Reason, SpanIndex};
use crate::matching::Rx;
use crate::rules;
use crate::text::Text;
use std::sync::LazyLock;

mod labels;
mod mentions;
mod shape;
mod structured;
mod urls;

/// "follow us", "our page", "official account": the account is a brand's.
static BRAND: LazyLock<Rx> = crate::rule!("contact.brand");
/// A handle: letters, digits, `.`, `_`, `-`, optionally after `@`.
static HANDLE: LazyLock<Rx> = crate::rule!("contact.handle");
/// A domain-like ending (`.com`, `.de/`): a host, not a handle.
static DOMAINISH: LazyLock<Rx> = LazyLock::new(|| rules::alternation("contact.domainish"));

/// The contact finder.
#[derive(Debug)]
pub struct Contacts;

impl Detector for Contacts {
    fn name(&self) -> &'static str {
        "contact"
    }

    fn find(&self, text: &Text, cues: &Cues, taken: &[Match]) -> Vec<Match> {
        find(text, &cues.folded, taken)
    }
}

/// The spans no username may overlap: e-mail addresses, IBANs, cards, checksum-validated and structured values, and
/// the profile URLs and usernames found so far.
pub(crate) struct Taken {
    /// The other finders' matches.
    fixed: SpanIndex,
    /// The spans taken since.
    added: GrowingSpans,
}

impl Taken {
    fn is_free(&self, a: usize, b: usize) -> bool {
        !self.fixed.overlaps(a, b) && !self.added.overlaps(a, b)
    }

    fn take(&mut self, a: usize, b: usize) {
        self.added.insert(a, b);
    }
}

/// A username at `a..b`, unless it overlaps a taken span; the span is taken when it is added.
fn add_username(out: &mut Vec<Match>, taken: &mut Taken, text: &Text, a: usize, b: usize, reason: Reason) {
    if taken.is_free(a, b) {
        out.push(Match::new(a, b, "USERNAME", text.sub(a, b), reason));
        taken.take(a, b);
    }
}

/// Profile URLs and usernames in `text` (`folded` is its folded copy); `found` holds the matches of the detectors
/// that ran before.
pub fn find(text: &Text, folded: &Text, found: &[Match]) -> Vec<Match> {
    let fixed = found
        .iter()
        .filter(|m| {
            matches!(m.kind.as_str(), "EMAIL" | "IBAN" | "CARD")
                || matches!(m.reason, Reason::Checksum | Reason::Structured)
        })
        .map(|m| (m.start, m.end));
    let mut taken = Taken { fixed: SpanIndex::new(fixed), added: GrowingSpans::default() };
    let mut out = urls::find(text, folded);
    for m in &out {
        taken.take(m.start, m.end);
    }
    labels::find(text, folded, &mut taken, &mut out);
    mentions::at_handles(text, folded, &mut taken, &mut out);
    structured::find(text, folded, &mut taken, &mut out);
    mentions::bare_handles(text, &mut taken, &mut out);
    out
}

/// Whether `s` ends like a domain or a file host.
fn domainish(s: &str) -> bool {
    let t = Text::new(s);
    !DOMAINISH.find_all(&t, 0, t.len()).is_empty()
}

/// Whether a brand's own account is announced in the 60 characters before `a`.
fn brand_before(folded: &Text, a: usize) -> bool {
    BRAND.find(folded, a.saturating_sub(60), a).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::fold::fold;

    pub(super) fn run_with(s: &str, found: &[Match]) -> Vec<(String, &'static str)> {
        let t = Text::new(s);
        let f = Text::from(fold(s));
        let kind = |k: &str| if k == "PROFILE_URL" { "PROFILE_URL" } else { "USERNAME" };
        find(&t, &f, found).into_iter().map(|m| (m.value, kind(&m.kind))).collect()
    }

    pub(super) fn run(s: &str) -> Vec<(String, &'static str)> {
        run_with(s, &[])
    }

    #[test]
    fn a_username_never_overlaps_an_e_mail_or_a_checksum_value() {
        let s = "user: marta_k92";
        assert_eq!(run(s), [("marta_k92".to_owned(), "USERNAME")]);
        let email = Match::new(6, 15, "EMAIL", "", Reason::Pattern);
        assert!(run_with(s, &[email]).is_empty());
        let checked = Match::new(6, 15, "NL_BSN", "", Reason::Checksum);
        assert!(run_with(s, &[checked]).is_empty());
        let context = Match::new(6, 15, "PHONE", "", Reason::Context);
        assert_eq!(run_with(s, &[context]).len(), 1, "a context match does not block");
    }

    #[test]
    fn domain_endings() {
        assert!(domainish("anna.example.com") && domainish("site.de/x") && !domainish("anna.k"));
    }
}
