//! E-mail addresses and profile URLs on the reserved `.example` top-level domain (RFC 2606), so a surrogate never
//! reaches anyone. The local part or handle keeps its style: separators, digit runs and length.
use super::stream::Stream;
use super::{Gen, SurrogateProfile};

const VOWELS: &[char] = &['a', 'e', 'i', 'o', 'u'];
const CONSONANTS: &[char] = &['b', 'd', 'f', 'g', 'k', 'l', 'm', 'n', 'p', 'r', 's', 't', 'v', 'z'];

/// The reserved top-level domain of every surrogate host.
const TLD: &str = "example";

/// Free-mail providers whose label `valid` keeps (`gmail.example`): a provider says little about a person, an
/// employer's domain a lot.
const FREE_MAIL: &[&str] = &[
    "aol",
    "arcor",
    "btinternet",
    "comcast",
    "daum",
    "fastmail",
    "free",
    "freenet",
    "gmail",
    "gmx",
    "googlemail",
    "hey",
    "hotmail",
    "icloud",
    "interia",
    "laposte",
    "libero",
    "live",
    "mac",
    "mail",
    "mailbox",
    "me",
    "msn",
    "naver",
    "o2",
    "onet",
    "orange",
    "outlook",
    "pm",
    "posteo",
    "proton",
    "protonmail",
    "qq",
    "rambler",
    "rediffmail",
    "seznam",
    "sky",
    "t-online",
    "terra",
    "tutanota",
    "uol",
    "virgilio",
    "web",
    "wp",
    "yahoo",
    "yandex",
    "ymail",
    "zoho",
];

/// Path segments that are a platform's own words, not an account (`/in/`, `/users/`, `profile.php`): kept.
const PLATFORM_WORDS: &[&str] = &[
    "add",
    "athletes",
    "c",
    "channel",
    "company",
    "id",
    "in",
    "mail",
    "member",
    "o",
    "p",
    "people",
    "profile",
    "profile.php",
    "profiles",
    "pub",
    "r",
    "show",
    "ti",
    "u",
    "user",
    "users",
];

/// Second-level labels that make a two-label public suffix with a country code (`co.uk`, `com.br`).
const SECOND_LEVEL: &[&str] = &["ac", "co", "com", "edu", "gob", "gov", "gv", "ne", "net", "or", "org"];

/// Labels drawn for a host whose name is not kept: from this many letters ...
const LABEL_MIN: u32 = 6;
/// ... to this many.
const LABEL_MAX: u32 = 10;

/// `template` with each run of letters replaced by a pronounceable one of the same length (consonants and vowels in
/// turn) and each digit by a random digit; other characters kept. Lower case.
fn word_like(template: &str, s: &mut Stream<'_>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut turn = 0;
    for c in template.chars() {
        if c.is_alphabetic() {
            if turn == 0 {
                turn = 1 + s.below(2);
            }
            out.push(if turn % 2 == 0 { *s.pick(VOWELS) } else { *s.pick(CONSONANTS) });
            turn += 1;
        } else {
            turn = 0;
            out.push(if c.is_ascii_digit() { s.digit() } else { c });
        }
    }
    out
}

/// The label of `host` that names the site: the one before its public suffix (`linkedin` in `es.linkedin.com`,
/// `yahoo` in `yahoo.co.uk`).
fn site_label(host: &str) -> &str {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    let two_level = n >= 3 && labels[n - 1].len() == 2 && SECOND_LEVEL.contains(&labels[n - 2]);
    let at = n.saturating_sub(if two_level { 3 } else { 2 });
    labels.get(at).copied().unwrap_or(host)
}

/// The surrogate host of a site label on `.example`: the label itself when `keep`, else a pronounceable label of
/// random length that owes nothing to the original.
fn host(label: &str, keep: bool, s: &mut Stream<'_>) -> String {
    let label = if keep {
        label.to_owned()
    } else {
        let len = LABEL_MIN + s.below(LABEL_MAX - LABEL_MIN + 1);
        word_like(&"a".repeat(len as usize), s)
    };
    format!("{label}.{TLD}")
}

/// An e-mail surrogate: the local part redrawn in its style, the domain on `.example`.
pub(crate) fn email(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let (local, domain) = value.rsplit_once('@')?;
    let label = site_label(domain).to_lowercase();
    let keep = g.profile == SurrogateProfile::Valid && FREE_MAIL.contains(&label.as_str());
    Some(format!("{}@{}", word_like(local, s), host(&label, keep, s)))
}

/// A profile URL surrogate: the scheme, a `www.` and the platform's path words kept, the platform's host on
/// `.example` (its name kept under `valid`), every other path segment, query value and fragment redrawn in its
/// style.
#[allow(clippy::unnecessary_wraps, reason = "a generator: every generator returns an Option")]
pub(crate) fn profile_url(g: &Gen<'_>, value: &str, s: &mut Stream<'_>) -> Option<String> {
    let (scheme, rest) = value.split_once("://").map_or(("", value), |(a, b)| (a, b));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host_part, path) = rest.split_at(end);
    let www = if host_part.starts_with("www.") { "www." } else { "" };
    let label = site_label(host_part).to_lowercase();
    let host = host(&label, g.profile == SurrogateProfile::Valid, s);
    let scheme = if scheme.is_empty() { String::new() } else { format!("{scheme}://") };
    Some(format!("{scheme}{www}{host}{}", account(path, s)))
}

/// The path, query and fragment of a profile URL with everything that may name the account redrawn: each path
/// segment but the platform's words, each query value (its key kept) and the fragment.
fn account(path: &str, s: &mut Stream<'_>) -> String {
    let (path, fragment) = path.split_once('#').map_or((path, None), |(p, f)| (p, Some(f)));
    let (path, query) = path.split_once('?').map_or((path, None), |(p, q)| (p, Some(q)));
    let segments: Vec<String> = path
        .split('/')
        .map(
            |seg| {
                if PLATFORM_WORDS.contains(&seg.to_lowercase().as_str()) {
                    seg.to_owned()
                } else {
                    word_like(seg, s)
                }
            },
        )
        .collect();
    let mut out = segments.join("/");
    if let Some(query) = query {
        let pairs: Vec<String> = query
            .split('&')
            .map(|kv| match kv.split_once('=') {
                Some((k, v)) => format!("{k}={}", word_like(v, s)),
                None => word_like(kv, s),
            })
            .collect();
        out = format!("{out}?{}", pairs.join("&"));
    }
    if let Some(fragment) = fragment {
        out = format!("{out}#{}", word_like(fragment, s));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_label_skips_prefixes() {
        assert_eq!(site_label("www.linkedin.com"), "linkedin");
        assert_eq!(site_label("mail.empresa.es"), "empresa");
        assert_eq!(site_label("gmail.com"), "gmail");
        assert_eq!(site_label("instagram.com"), "instagram");
        assert_eq!(site_label("es.linkedin.com"), "linkedin");
        assert_eq!(site_label("old.reddit.com"), "reddit");
        assert_eq!(site_label("yahoo.co.uk"), "yahoo");
        assert_eq!(site_label("localhost"), "localhost");
    }

    fn url(value: &str, profile: SurrogateProfile) -> String {
        let key = crate::engine::PlaceholderKey::new(b"k");
        let g = Gen { family: "PROFILE_URL", profile, today: (2026, 12, 1), unverified: false };
        let mut s = Stream::new(&key, [7; 32], 0);
        profile_url(&g, value, &mut s).unwrap()
    }

    #[test]
    fn every_part_that_may_name_the_account_is_redrawn() {
        for (value, gone) in [
            ("https://x.com/janedoe?s=21", &["janedoe"][..]),
            ("https://instagram.com/jane.doe.83?igsh=MXQ4dGRk", &["jane", "doe", "MXQ4dGRk"]),
            ("github.com/janedoe?tab=repositories", &["janedoe", "repositories"]),
            ("https://stackoverflow.com/users/1234567/jane-doe", &["1234567", "jane", "doe"]),
            ("https://www.tiktok.com/@jane.doe?lang=en", &["jane", "doe"]),
            ("https://www.linkedin.com/in/jane-doe-4a1b2c/", &["jane", "doe", "4a1b2c"]),
            ("facebook.com/profile.php?id=100024", &["100024"]),
            ("https://signal.me/#p/+34612345678", &["612345678"]),
        ] {
            for profile in [SurrogateProfile::Invalid, SurrogateProfile::Valid] {
                let out = url(value, profile);
                for g in gone {
                    assert!(!out.contains(g), "{value} -> {out}");
                }
            }
        }
        let out = url("https://stackoverflow.com/users/1234567/jane-doe/", SurrogateProfile::Valid);
        assert!(out.starts_with("https://stackoverflow.example/users/") && out.ends_with('/'), "{out}");
        assert!(
            url("https://es.linkedin.com/in/jane", SurrogateProfile::Valid).starts_with("https://linkedin.example/in/")
        );
    }

    #[test]
    fn an_invalid_host_owes_nothing_to_the_original() {
        let key = crate::engine::PlaceholderKey::new(b"k");
        let g = Gen { family: "EMAIL", profile: SurrogateProfile::Invalid, today: (2026, 12, 1), unverified: false };
        let lengths: std::collections::HashSet<usize> = (0..32)
            .map(|i| {
                let out = email(&g, "ana.garcia@acme-holdings.com", &mut Stream::new(&key, [i; 32], 0)).unwrap();
                let label = out.split('@').nth(1).unwrap().trim_end_matches(".example");
                assert!(label.chars().all(|c| c.is_ascii_lowercase()), "{out}");
                label.len()
            })
            .collect();
        assert!(lengths.len() > 1 && lengths.iter().all(|n| (6..=10).contains(n)), "{lengths:?}");
    }
}
