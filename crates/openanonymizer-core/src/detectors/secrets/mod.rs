//! Credentials and API keys (`SECRET`, `SECRET_UNVERIFIED`).
//!
//! Three layers, all rules-only: provider formats (the `[[provider]]` rules of `rules/secrets.toml`, which also
//! name the source of each format), structured credentials (PEM bodies, URL / connection-string passwords,
//! Authorization headers, curl -u, labelled passwords) and a generic rule (a secret label + a high-entropy value).
//! The patterns are rules of `rules/secrets.toml`, or plain regexes in the code (`rx!`); `(.)\1{5,}` (a
//! backreference) is a hand-written scan.

use crate::cues::Cues;
use crate::detectors::secrets::checks::{jwt_ok, run_check};
use crate::detectors::secrets::labels::{kw_near, label, label_after, LabelKind};
use crate::detectors::secrets::rules::{Mode, Rule, RuleKind, NEEDLES, RULES};
use crate::detectors::secrets::values::{entropy_ok, placeholder, pw_ok, pw_value_ok, shannon};
use crate::detectors::{Detector, Match, Reason};
use crate::matching::Rx;
use crate::rule;
use crate::text::chars;
use crate::text::Text;
use crate::util::trim_end_chars;
use std::sync::LazyLock;

mod checks;
mod labels;
mod rules;
mod values;

pub(crate) type LazyRx = LazyLock<Rx>;

static PEM: LazyRx = rule!("secrets.pem");
static URL_PW: LazyRx = rule!("secrets.url_pw");
static KV_PW: LazyRx = rule!("secrets.kv_pw");
static AUTH_HDR: LazyRx = rule!("secrets.auth_hdr");
static BEARER: LazyRx = rule!("secrets.bearer");
static API_HDR: LazyRx = rule!("secrets.api_hdr");
static CURL_U: LazyRx = rule!("secrets.curl_u");
static PW_LABEL: LazyRx = rule!("secrets.pw_label");
static PW_SEP: LazyRx = rule!("secrets.pw_sep");
static PW_VAL: LazyRx = rule!("secrets.pw_val");
static VALUE: LazyRx = rule!("secrets.value");
static QUICK: LazyRx = rule!("secrets.quick");
static ANY_PW: LazyRx = rule!("secrets.any_pw");
static ANY_KW: LazyRx = rule!("secrets.any_kw");
static PUBLIC: LazyRx = rule!("secrets.public");
static PUBLIC_BLOCK: LazyRx = rule!("secrets.public_block");
static FIREBASE_CTX: LazyRx = rule!("secrets.firebase_ctx");

/// The secrets finder.
#[derive(Debug)]
pub struct Secrets;

impl Detector for Secrets {
    fn name(&self) -> &'static str {
        "secrets"
    }

    fn find(&self, text: &Text, cues: &Cues, _taken: &[Match]) -> Vec<Match> {
        find(text, &cues.folded, cues.strict())
    }
}

/// The secrets in `text`; `folded` is its case-folded form, `strict` the strict rule switch.
pub fn find(text: &Text, folded: &Text, strict: bool) -> Vec<Match> {
    let has_password_word = ANY_PW.is_match(text);
    if !has_password_word && !QUICK.is_match(text) {
        return vec![];
    }
    let mut scan = Scan {
        text,
        folded,
        strict,
        has_password_word,
        has_keyword: ANY_KW.is_match(folded),
        out: vec![],
        taken: vec![],
    };
    scan.reserve_public_material();
    scan.private_keys();
    scan.provider_formats();
    scan.structured_credentials();
    scan.labelled_passwords();
    scan.labelled_values();
    scan.out
}

/// The state of one scan: the findings so far and the spans no later layer may report.
struct Scan<'t> {
    text: &'t Text,
    folded: &'t Text,
    strict: bool,
    /// The text has a password word, so the password layers can match.
    has_password_word: bool,
    /// The folded text has a provider keyword, so the labelled provider rules can match.
    has_keyword: bool,
    out: Vec<Match>,
    taken: Vec<(usize, usize)>,
}

impl Scan<'_> {
    fn is_free(&self, a: usize, b: usize) -> bool {
        self.taken.iter().all(|&(x, y)| b <= x || a >= y)
    }

    fn add(&mut self, a: usize, b: usize, kind: &str, reason: Reason) {
        if b > a && self.is_free(a, b) {
            self.taken.push((a, b));
            self.out.push(Match::new(a, b, kind, self.text.sub(a, b), reason));
        }
    }

    /// Certificate and public-key blocks, and keys that are public by design, block the later layers.
    fn reserve_public_material(&mut self) {
        let (text, n) = (self.text, self.text.len());
        if text.as_str().contains("-----BEGIN") {
            for m in PUBLIC_BLOCK.find_all(text, 0, n) {
                self.taken.push((m.start, m.end));
            }
        }
        for m in PUBLIC.find_all(text, 0, n) {
            let mut e = m.end;
            while e < n && (chars::is_alphanumeric(text.ch(e)) || "_-+/=".contains(text.ch(e))) {
                e += 1;
            }
            self.taken.push((m.start, e));
        }
    }

    /// The body of a PEM private key.
    fn private_keys(&mut self) {
        let text = self.text;
        if !text.as_str().contains("PRIVATE KEY") {
            return;
        }
        for m in PEM.find_all(text, 0, text.len()) {
            let (a, mut b) = m.named("v").expect("the PEM rule always captures its body");
            while b > a && " \t\r\n".contains(text.ch(b - 1)) {
                b -= 1;
            }
            let body = text.sub(a, b);
            if !placeholder(&body.replace('\n', ""), None, true) || body.chars().count() > 120 {
                self.add(a, b, "SECRET", Reason::Pattern);
            }
        }
    }

    /// The provider formats, each tried only when one of its literal needles occurs in the text.
    fn provider_formats(&mut self) {
        let s = self.text.as_str();
        let needles = &*NEEDLES;
        let present: Option<Vec<bool>> = needles.ac.as_ref().map(|ac| {
            let mut found = vec![false; needles.count];
            for m in ac.find_overlapping_iter(s) {
                found[m.pattern().as_usize()] = true;
            }
            found
        });
        for (index, rule) in RULES.iter().enumerate() {
            let hit = match &present {
                Some(found) => needles.by_rule[index].iter().any(|&k| found[k]),
                None => rule.needles.iter().any(|needle| s.contains(needle.as_str())),
            };
            if !rule.needles.is_empty() && !hit {
                continue;
            }
            if rule.mode == Mode::Labelled {
                if let Some(kw) = &rule.kw {
                    if !self.has_keyword || !kw.is_match(self.folded) {
                        continue;
                    }
                }
            }
            for m in rule.rx.find_all(self.text, 0, self.text.len()) {
                let (a, b) = if rule.has_v {
                    m.named("v").expect("a rule with a value group always captures it")
                } else {
                    (m.start, m.end)
                };
                self.provider_value(rule, a, b);
            }
        }
    }

    /// Judges one match `a..b` of a provider rule by the rule's mode.
    fn provider_value(&mut self, rule: &Rule, a: usize, b: usize) {
        let (text, folded, strict) = (self.text, self.folded, self.strict);
        let v = text.sub(a, b);
        if !self.is_free(a, b) {
            return;
        }
        let body = if rule.body_after_prefix { v.split_once('_').map(|x| x.1) } else { None };
        if placeholder(v, body, rule.repeats_ok) || (rule.kind == RuleKind::Jwt && !jwt_ok(v)) {
            return;
        }
        if rule.kind == RuleKind::GcpApiKey
            && !strict
            && FIREBASE_CTX.find(text, a.saturating_sub(400), b + 400).is_some()
        {
            self.taken.push((a, b)); // a Firebase web config apiKey: public by design
            return;
        }
        let lab = label(text, folded, a);
        if lab == Some(LabelKind::NotSecret) && rule.mode != Mode::Checksum && rule.kind == RuleKind::Jwt && !strict {
            return; // an anon / publishable JWT
        }
        let keyword_near = || rule.kw.as_ref().is_some_and(|kw| kw_near(folded, a, b, kw));
        match rule.mode {
            Mode::Format => self.add(a, b, "SECRET", Reason::Pattern),
            Mode::Checksum => {
                let check = rule.chk.expect("a checksum rule names its check");
                if run_check(check, v) {
                    self.add(a, b, "SECRET", Reason::Checksum);
                } else if lab == Some(LabelKind::Secret) || strict || keyword_near() || label_after(folded, b) {
                    self.add(a, b, "SECRET_UNVERIFIED", Reason::Context);
                }
            }
            Mode::Labelled => {
                if lab == Some(LabelKind::Secret) || (lab.is_none() && keyword_near()) {
                    let random =
                        entropy_ok(v) || (v.chars().count() >= 16 && shannon(v) >= 3.0 && !placeholder(v, None, false));
                    if random {
                        self.add(a, b, "SECRET", Reason::Context);
                    }
                }
            }
        }
    }

    /// Passwords in URLs, key-value pairs, Authorization and API-key headers and `curl -u`.
    fn structured_credentials(&mut self) {
        let (text, n) = (self.text, self.text.len());
        let s = text.as_str();
        if s.contains("://") {
            self.password_values(&URL_PW);
        }
        if s.contains('=') && self.has_password_word {
            self.password_values(&KV_PW);
        }
        let low = s.to_lowercase();
        if low.contains("auth") || low.contains("bearer") {
            for rx in [&*AUTH_HDR, &*BEARER] {
                for found in rx.find_all(text, 0, n) {
                    let (a, b0) = found.named("v").expect("the header rules always capture the value");
                    let value = trim_end_chars(text.sub(a, b0), ".,;:)");
                    let b = a + value.chars().count();
                    if value.chars().count() >= 12 && !placeholder(value, None, true) && shannon(value) >= 3.0 {
                        self.add(a, b, "SECRET", Reason::Structured);
                    }
                }
            }
        }
        if low.contains("key") || low.contains("token") {
            for found in API_HDR.find_all(text, 0, n) {
                let (a, b) = found.named("v").expect("the API-key header rule always captures the value");
                if entropy_ok(text.sub(a, b)) {
                    self.add(a, b, "SECRET", Reason::Structured);
                }
            }
        }
        if (s.contains("-u") || s.contains("--user")) && low.contains("curl") {
            self.password_values(&CURL_U);
        }
    }

    /// The `v` group of every match of `rx` that looks like a real password.
    fn password_values(&mut self, rx: &Rx) {
        let text = self.text;
        for m in rx.find_all(text, 0, text.len()) {
            let (a, b) = m.named("v").expect("the password rules always capture the value");
            if pw_value_ok(text.sub(a, b)) {
                self.add(a, b, "SECRET", Reason::Structured);
            }
        }
    }

    /// A value after a password label and its separator.
    fn labelled_passwords(&mut self) {
        if !self.has_password_word {
            return;
        }
        let (text, folded) = (self.text, self.folded);
        for m in PW_LABEL.find_all(folded, 0, folded.len()) {
            let Some(sep) = PW_SEP.find_anchored(folded, m.end, folded.len()) else { continue };
            let Some(vm) = PW_VAL.find_anchored(text, sep.end, text.len()) else { continue };
            let v = trim_end_chars(text.sub(vm.start, vm.end), ".,;:!?)]");
            if pw_ok(v) {
                let e = vm.start + v.chars().count();
                self.add(vm.start, e, "SECRET", Reason::Context);
            }
        }
    }

    /// A high-entropy value after a secret label (with the strict rule switches, a long and very random one without a
    /// label).
    fn labelled_values(&mut self) {
        let text = self.text;
        for m in VALUE.find_all(text, 0, text.len()) {
            let a = m.start;
            let v = trim_end_chars(text.sub(m.start, m.end), ".,-");
            let b = a + v.chars().count();
            if !self.is_free(a, b) || !entropy_ok(v) {
                continue;
            }
            let lab = label(text, self.folded, a);
            if lab == Some(LabelKind::Secret)
                || (self.strict && lab.is_none() && v.chars().count() >= 32 && shannon(v) >= 4.5)
            {
                self.add(a, b, "SECRET", Reason::Context);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::secrets::checks::{encode_base, B62};

    /// A synthetic high-entropy value (random letters and digits, not a real credential).
    pub(super) const V: &str = "Zq8rT2mWx9LkP4vN7bYc3HdJ6sFgR1aE";

    fn find_in(s: &str, strict: bool) -> Vec<(usize, usize, String, Reason)> {
        let t = Text::new(s);
        let folded = Text::new(&crate::text::fold::fold(s));
        find(&t, &folded, strict).into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect()
    }

    fn found(s: &str) -> Vec<(usize, usize, String, Reason)> {
        find_in(s, false)
    }

    /// A GitHub-format token whose last six characters are base62(crc32(body)), built here from `body`.
    pub(super) fn github_token(prefix: &str, body: &str) -> String {
        assert_eq!(body.chars().count(), 30);
        format!("{prefix}_{body}{}", encode_base(u64::from(crc32fast::hash(body.as_bytes())), B62, 6))
    }

    #[test]
    fn a_labelled_high_entropy_value_is_a_secret() {
        for label in ["api_key = ", "API_KEY=", "secret: ", "client_secret: "] {
            let s = format!("{label}{V}");
            let a = label.chars().count();
            assert_eq!(found(&s), [(a, a + 32, "SECRET".to_owned(), Reason::Context)], "{s}");
        }
    }

    #[test]
    fn an_unlabelled_value_needs_the_strict_switches() {
        let s = format!("value {V}");
        assert!(found(&s).is_empty());
        assert_eq!(find_in(&s, true), [(6, 38, "SECRET".to_owned(), Reason::Context)]);
    }

    #[test]
    fn negative_labels_veto_the_generic_rule() {
        for s in [format!("public_key = {V}"), format!("commit {V}"), format!("request id {V}")] {
            assert!(found(&s).is_empty(), "{s}");
        }
    }

    #[test]
    fn placeholder_values_are_not_secrets() {
        for s in [
            "api_key = your_api_key_here_Zq8rT2mW",
            "api_key = xxxxxxxxxxxxxxxxxxxxxxxx",
            "api_key = ${API_KEY}",
            "api_key = <API_KEY>",
            "api_key = AKIAIOSFODNN7EXAMPLE",
            "Authorization: Bearer xxxxxxxxxxxxxxxx",
            "password: ********",
            "password: changeme",
        ] {
            assert!(found(s).is_empty(), "{s}: {:?}", found(s));
        }
    }

    #[test]
    fn provider_formats() {
        let s = format!("stripe key sk_live_{V}");
        assert_eq!(found(&s), [(11, 51, "SECRET".to_owned(), Reason::Pattern)]);
        // a publishable key is public by design
        assert!(found(&format!("stripe publishable key pk_live_{V}")).is_empty());
    }

    #[test]
    fn github_tokens_are_checked_then_labelled() {
        let ok = github_token("ghp", "SyntheticGithubTokenBody987654");
        assert_eq!(found(&ok), [(0, 40, "SECRET".to_owned(), Reason::Checksum)]);
        // a failing checksum is reported only with a label or keyword nearby
        let mut bad = ok.clone();
        let last = bad.pop().unwrap();
        bad.push(if last == 'A' { 'B' } else { 'A' });
        assert_eq!(found(&format!("github token {bad}")), [(13, 53, "SECRET_UNVERIFIED".to_owned(), Reason::Context)]);
    }

    #[test]
    fn structured_credentials() {
        assert_eq!(found(&format!("Authorization: Bearer {V}")), [(22, 54, "SECRET".to_owned(), Reason::Structured)]);
        assert_eq!(
            found("curl -u admin:Kx7mQ2vLp9wZ https://api.example.com"),
            [(14, 26, "SECRET".to_owned(), Reason::Structured)]
        );
        assert_eq!(found("password: Tr0ub4dor&3xyz"), [(10, 24, "SECRET".to_owned(), Reason::Context)]);
    }

    #[test]
    fn pem_private_keys_report_the_body_and_public_blocks_are_skipped() {
        let body = format!("MIIEowIBAAKCAQEA{V}{V}\n{V}{V}");
        let private = format!("-----BEGIN RSA PRIVATE KEY-----\n{body}\n-----END RSA PRIVATE KEY-----");
        let got = found(&private);
        assert_eq!(got.len(), 1);
        assert_eq!(Text::new(&private).sub(got[0].0, got[0].1), body);
        assert_eq!(got[0].3, Reason::Pattern);
        let public =
            format!("-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A{V}\n-----END PUBLIC KEY-----");
        assert!(found(&public).is_empty());
        assert!(found("-----BEGIN PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----").is_empty(), "elided body");
    }

    #[test]
    fn offsets_are_code_points_after_non_ascii_text() {
        let s = format!("\u{1f511} cl\u{e9} \u{2014} api_key = {V}");
        let got = found(&s);
        assert_eq!(got.len(), 1);
        assert_eq!(Text::new(&s).sub(got[0].0, got[0].1), V);
    }

    #[test]
    fn no_trigger_no_work() {
        assert!(found("an ordinary sentence with nothing to hide").is_empty());
        assert!(found("").is_empty());
    }
}
