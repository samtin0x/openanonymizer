//! Credentials: a documented provider prefix (`ghp_`, `sk-proj-`, `AKIA`), the length and the alphabet kept, every
//! other letter and digit drawn again. A token format with a checksum (GitHub's and npm's CRC32) gets a wrong one,
//! so secret scanners never take a surrogate for a live credential.
use super::stream::Stream;
use super::Gen;

/// The documented prefixes of provider tokens (`rules/secrets.toml`), separated by spaces. They name a service, not
/// a person, so they are kept; anything else in a secret, a labelled password above all, is drawn again in full.
const PROVIDER_PREFIXES: &str = "\
    A3T ABIA ABSK ACCA AGE-SECRET-KEY-1 AGPA AIDA AIPA AIza AKCp AKIA ANPA ANVA AROA ASIA ATATT ATBB CCIPAT_ \
    CCIPRJ_ CLOJARS_ EAAA EAAC EAAM FLWPUBK_TEST- FLWSECK_TEST- GOCSPX- GR1348941 HRKU-AA LTAI NRAA- NRAK- \
    NRII- PMAK- SG. access-development- access-production- access-sandbox- api_org_ da2- dapi dckr_oat_ \
    dckr_pat_ dnkey- doo_v1_ dop_v1_ dor_v1_ dp.audit. dp.ct. dp.pt. dp.sa. dp.scim. dp.st. dt0c01. \
    duffel_live_ duffel_test_ eyJ fc- figd_ fio-u- fm1a_ fm1r_ fm2_ fo1_ gho_ ghp_ ghr_ ghs_ ghu_ github_pat_ \
    glagent- glc_ glcbt- gldt- glffct- glft- glimt- gloas- glpat- glptt- glrt- glrtr- glsa_ glsoat- glwt- gsk_ \
    hawk. hf_ hvb. hvr. hvs. ico- key- lin_api_ lsv2_pt_ lsv2_sk_ nfp_ npm_ ntn_ ops_ p8e- pk_live_ pk_test_ \
    pnu_ pplx- pscale_oauth_ pscale_pw_ pscale_tkn_ pubkey- pul- pypi- r8_ rdme_ re_ rk_live_ rk_prod_ rk_test_ \
    rubygems_ sb_secret_ sbp_ secret_ sgp_ sha256~ shippo_live_ shippo_test_ shpat_ shpca_ shppa_ shpss_ \
    sk-admin- sk-ant- sk-or-v1- sk-proj- sk-svcacct- sk- sk_live_ sk_prod_ sk_test_ sk_ sl. sm_aat_ sm_pat_ \
    sm_sat_ sntrys_ sntryu_ sq0atp- sq0csp- sqa_ sqp_ squ_ tfp_ tk-us- tvly-dev- tvly-prod- tvly- whsec_ xai- \
    xapp- xkeysib- xoxa- xoxb- xoxe- xoxp- xoxr- xoxs- xsmtpsib- ya29.";

/// Token prefixes whose last six characters are the base62 CRC32 of the 30 before them.
const CRC_PREFIXES: &[&str] = &["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "npm_"];

const BASE62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// The provider prefix of `token`: the longest documented prefix it starts with, followed by more of the token.
fn prefix(token: &str) -> &str {
    PROVIDER_PREFIXES
        .split_ascii_whitespace()
        .filter(|p| token.len() > p.len() && token.starts_with(*p))
        .max_by_key(|p| p.len())
        .map_or("", |p| &token[..p.len()])
}

/// A credential surrogate. Only a single token is replaced this way; a value with spaces, lines or a URL (a key
/// block, a connection string) gets a placeholder.
pub(crate) fn generate(_: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    if value.is_empty() || !value.chars().all(|c| c.is_ascii_alphanumeric() || "_-+/=.~".contains(c)) {
        return None;
    }
    let keep = prefix(value);
    let body: String = value[keep.len()..]
        .chars()
        .map(|c| match c {
            '0'..='9' => s.digit(),
            'A'..='Z' => s.upper(),
            'a'..='z' => s.upper().to_ascii_lowercase(),
            _ => c,
        })
        .collect();
    let token = format!("{keep}{body}");
    Some(if checksum_ok(&token) { spoil(&token) } else { token })
}

/// Whether a GitHub- or npm-style token carries a correct checksum.
fn checksum_ok(token: &str) -> bool {
    let Some(p) = CRC_PREFIXES.iter().find(|p| token.starts_with(**p)) else { return false };
    let body = &token[p.len()..];
    if body.len() != 36 || !body.is_ascii() {
        return false;
    }
    body[30..] == base62(crc32fast::hash(&body.as_bytes()[..30]))
}

/// Six base62 digits of `n`, most significant first.
fn base62(mut n: u32) -> String {
    let mut out = [b'0'; 6];
    for slot in out.iter_mut().rev() {
        *slot = BASE62[(n % 62) as usize];
        n /= 62;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `token` with its last character changed, so the checksum fails.
fn spoil(token: &str) -> String {
    let mut chars: Vec<char> = token.chars().collect();
    if let Some(last) = chars.last_mut() {
        *last = if *last == 'A' { 'B' } else { 'A' };
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_prefixes() {
        assert_eq!(prefix("ghp_abc123"), "ghp_");
        assert_eq!(prefix("sk-proj-abc123"), "sk-proj-");
        assert_eq!(prefix("github_pat_11AB"), "github_pat_");
        assert_eq!(prefix("xoxb-123-456"), "xoxb-");
        assert_eq!(prefix("AKIAIOSFODNN7EXAMPLE"), "AKIA");
        assert_eq!(prefix("HoE8orrWBZ8B="), "");
        assert_eq!(prefix("sk-ant-api03-abc"), "sk-ant-");
        assert_eq!(prefix("correct-horse-battery-staple"), "");
        assert_eq!(prefix("MariaGarcia-1985"), "");
        assert_eq!(prefix("ghp_"), "", "a prefix alone is no token");
    }

    #[test]
    fn a_token_with_a_right_checksum_is_spoiled() {
        let body30 = "aBcDeFgHiJkLmNoPqRsTuVwXyZ0123";
        let token = format!("ghp_{body30}{}", base62(crc32fast::hash(body30.as_bytes())));
        assert!(checksum_ok(&token));
        assert!(!checksum_ok(&spoil(&token)));
    }
}
