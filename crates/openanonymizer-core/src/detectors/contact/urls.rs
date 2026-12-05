//! Profile URLs: a platform's account path, or any `https://<host>/@<user>` (Mastodon, Medium, YouTube, Threads).
use super::brand_before;
use crate::detectors::{GrowingSpans, Match, Reason};
use crate::matching::Rx;
use crate::rules;

use crate::text::Text;
use std::collections::HashSet;
use std::sync::LazyLock;

/// A platform host and its account path, in named groups `d0`/`p0` ... `d3`/`p3`: LinkedIn, GitHub, GitLab, and
/// the other platforms.
static PLATFORM: LazyLock<Rx> = crate::rule!("contact.platform");
static AT_PATH: LazyLock<Rx> = crate::rule!("contact.at_path");
/// A platform name somewhere in the text: the URL rules run only then.
static HINT: LazyLock<Rx> = crate::rule!("contact.url_hint");
/// VK groups, public pages and posts.
static VK_GROUP: LazyLock<Rx> = crate::rule!("contact.vk_group");
/// The platforms' own pages, per group: never an account.
static RESERVED: LazyLock<[HashSet<String>; 4]> = LazyLock::new(|| {
    [
        HashSet::new(),
        rules::set("contact.reserved_github"),
        rules::set("contact.reserved_gitlab"),
        rules::set("contact.reserved_social"),
    ]
});
/// The group of the platforms whose paths need a per-host check.
const SOCIAL: usize = 3;
/// Punctuation that ends a sentence rather than the URL.
const TRAILING: &str = ".,:;!?)]}'\"";

pub(super) fn find(text: &Text, folded: &Text) -> Vec<Match> {
    let mut out: Vec<Match> = vec![];
    if !text.as_str().contains('/') || !HINT.is_match(text) {
        return out;
    }
    for m in PLATFORM.find_all(text, 0, text.len()) {
        let Some((group, host, path)) = (0..4).find_map(|i| {
            let d = m.named(&format!("d{i}"))?;
            let p = m.named(&format!("p{i}"))?;
            Some((i, text.sub(d.0, d.1).to_lowercase(), text.sub(p.0, p.1)))
        }) else {
            continue;
        };
        let seg = first_segment(path);
        if seg.is_empty() || RESERVED[group].contains(&seg) {
            continue;
        }
        if group == SOCIAL && !social_account(&host, path, &seg) {
            continue;
        }
        let (a, b) = (m.start, trim_trailing(text, m.start, m.end));
        if !brand_before(folded, a) {
            out.push(Match::new(a, b, "PROFILE_URL", text.sub(a, b), Reason::Pattern));
        }
    }
    if text.as_str().contains("/@") {
        let mut kept = GrowingSpans::default();
        for o in &out {
            kept.insert(o.start, o.end);
        }
        for m in AT_PATH.find_all(text, 0, text.len()) {
            let (a, b) = (m.start, trim_trailing(text, m.start, m.end));
            if kept.contains(a) || brand_before(folded, a) {
                continue;
            }
            kept.insert(a, b);
            out.push(Match::new(a, b, "PROFILE_URL", text.sub(a, b), Reason::Pattern));
        }
    }
    out
}

/// The first path segment, lower-cased, without a leading `@` or a query.
fn first_segment(path: &str) -> String {
    let p = path.trim_start_matches('@');
    let seg = p.split('/').next().unwrap_or_default();
    (seg.split('?').next().unwrap_or_default()).to_lowercase()
}

/// Whether the path names an account on a host that also serves pages: YouTube, Medium and TikTok accounts start
/// with `@`, VK groups and Facebook's `profile.php` without an id are not accounts.
fn social_account(host: &str, path: &str, seg: &str) -> bool {
    match host {
        "youtube.com" | "medium.com" | "tiktok.com" => path.starts_with('@'),
        "vk.com" | "vkontakte.ru" => !VK_GROUP.is_match_at_start(seg),
        "facebook.com" | "fb.com" | "m.facebook.com" => seg != "profile.php" || path.contains("id="),
        _ => true,
    }
}

/// The end of the URL without the punctuation that follows it in the sentence.
fn trim_trailing(text: &Text, a: usize, mut b: usize) -> usize {
    while b > a && TRAILING.contains(text.ch(b - 1)) {
        b -= 1;
    }
    b
}

#[cfg(test)]
mod tests {
    use super::super::tests::run;

    fn urls(s: &str) -> Vec<String> {
        run(s).into_iter().filter(|(_, k)| *k == "PROFILE_URL").map(|(v, _)| v).collect()
    }

    #[test]
    fn account_paths() {
        assert_eq!(
            urls("see https://www.linkedin.com/in/marta-kowal-4a1b2c/ now"),
            ["https://www.linkedin.com/in/marta-kowal-4a1b2c/"]
        );
        assert_eq!(urls("code at github.com/olli-pekka."), ["github.com/olli-pekka"]);
        assert_eq!(
            urls("tiktok.com/@ana.vibes and youtube.com/@anaplays"),
            ["tiktok.com/@ana.vibes", "youtube.com/@anaplays"]
        );
        assert_eq!(urls("on medium and at https://social.example/@ilse"), ["https://social.example/@ilse"]);
        assert!(urls("toot at https://social.example/@ilse").is_empty(), "no platform named in the text");
    }

    #[test]
    fn platform_pages_stay() {
        assert!(urls("github.com/features and youtube.com/watch and vk.com/club123").is_empty());
        assert!(urls("facebook.com/profile.php without an id").is_empty());
        assert_eq!(urls("facebook.com/profile.php?id=100024").len(), 1);
    }

    #[test]
    fn a_brand_account_stays() {
        assert!(urls("Follow us on instagram.com/acmeshoes").is_empty());
    }
}
