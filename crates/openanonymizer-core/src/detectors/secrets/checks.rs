//! Provider checksums and structure checks: GitHub and GitLab token checksums, Discord user ids, JWTs.

use crate::detectors::secrets::rules::Check;

pub(crate) const B62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const B36: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// `n` in the digits of `alpha`, zero-padded on the left to `width` digits.
pub(crate) fn encode_base(mut n: u64, alpha: &[u8], width: usize) -> String {
    let mut s: Vec<u8> = vec![];
    let k = alpha.len() as u64;
    while n > 0 {
        s.push(alpha[usize::try_from(n % k).expect("a remainder below the alphabet length")]);
        n /= k;
    }
    while s.len() < width {
        s.push(alpha[0]);
    }
    s.reverse();
    String::from_utf8(s).expect("the alphabets are ASCII")
}

fn gh_crc(v: &str) -> bool {
    let Some((_, body)) = v.split_once('_') else { return false };
    let b: Vec<char> = body.chars().collect();
    if b.len() != 36 {
        return false;
    }
    let head: String = b[..30].iter().collect();
    let tail: String = b[30..].iter().collect();
    encode_base(u64::from(crc32fast::hash(head.as_bytes())), B62, 6) == tail
}

fn gl_routable(v: &str) -> bool {
    let c: Vec<char> = v.chars().collect();
    if c.len() < 12 {
        return false;
    }
    let head: String = c[..c.len() - 7].iter().collect();
    let crc: String = c[c.len() - 7..].iter().collect();
    encode_base(u64::from(crc32fast::hash(head.as_bytes())), B36, 7) == crc
}

/// Strict base64 decoding of the standard or URL-safe alphabet with the missing padding added; `None` on error.
fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut t: String = s
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    let n = t.chars().count();
    for _ in 0..((4 - n % 4) % 4) {
        t.push('=');
    }
    // the whole string must match [A-Za-z0-9+/]*={0,2}
    let bytes = t.as_bytes();
    let body_end = bytes.iter().position(|&b| b == b'=').unwrap_or(bytes.len());
    if !bytes[..body_end].iter().all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/') {
        return None;
    }
    let pad = &bytes[body_end..];
    if pad.len() > 2 || !pad.iter().all(|&b| b == b'=') {
        return None;
    }
    // decode the data characters and stop at the padding; a lone trailing character cannot be decoded
    let data = &bytes[..body_end];
    if data.len() % 4 == 1 {
        return None;
    }
    let val = |b: u8| -> u32 {
        match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a') + 26,
            b'0'..=b'9' => u32::from(b - b'0') + 52,
            b'+' => 62,
            _ => 63,
        }
    };
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for &b in data {
        acc = (acc << 6) | val(b);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn discord(v: &str) -> bool {
    let first = v.split('.').next().unwrap_or("");
    match decode_base64(first) {
        Some(d) => !d.is_empty() && d.iter().all(u8::is_ascii_digit) && (15..=20).contains(&d.len()),
        None => false,
    }
}

pub(crate) fn run_check(c: Check, v: &str) -> bool {
    match c {
        Check::GithubCrc32 => gh_crc(v),
        Check::GitlabRoutable => gl_routable(v),
        Check::Discord => discord(v),
    }
}

pub(crate) fn jwt_ok(token: &str) -> bool {
    let mut it = token.split('.');
    let h = it.next().unwrap_or("");
    let p = it.next().unwrap_or("");
    let hd = decode_base64(h);
    let pd = decode_base64(p);
    let parse = |d: &Option<Vec<u8>>| -> Result<Option<serde_json::Value>, ()> {
        match d {
            Some(b) if !b.is_empty() => {
                let s = std::str::from_utf8(b).map_err(|_| ())?;
                serde_json::from_str::<serde_json::Value>(s).map(Some).map_err(|_| ())
            }
            _ => Ok(None),
        }
    };
    let (Ok(hj), Ok(pj)) = (parse(&hd), parse(&pd)) else { return false };
    match &hj {
        Some(serde_json::Value::Object(m)) if m.contains_key("alg") => {}
        _ => return false,
    }
    if let Some(serde_json::Value::Object(m)) = &pj {
        if m.get("role").and_then(|x| x.as_str()) == Some("anon") {
            return false;
        }
        if m.get("sub").and_then(|x| x.as_str()) == Some("1234567890")
            && m.get("name").and_then(|x| x.as_str()) == Some("John Doe")
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::secrets::tests::github_token;

    #[test]
    fn b64() {
        assert_eq!(decode_base64("eyJhbGciOiJIUzI1NiJ9").as_deref(), Some(&b"{\"alg\":\"HS256\"}"[..]));
        assert_eq!(decode_base64("abcde"), None);
        // the URL-safe alphabet and missing padding are accepted too
        assert_eq!(decode_base64("-_8").as_deref(), Some(&[0xfb, 0xff][..]));
        assert_eq!(decode_base64("YQ").as_deref(), Some(&b"a"[..]));
        assert_eq!(decode_base64("Y Q"), None, "no whitespace");
        assert_eq!(decode_base64("").as_deref(), Some(&b""[..]));
    }

    #[test]
    fn base_encodes_with_left_padding() {
        assert_eq!(encode_base(0, B62, 6), "000000");
        assert_eq!(encode_base(61, B62, 2), "0z");
        assert_eq!(encode_base(62, B62, 1), "10");
        assert_eq!(encode_base(35, B36, 3), "00z");
    }

    #[test]
    fn github_token_checksum() {
        // synthetic token: 30-char body + base62(crc32(body)), computed independently with zlib
        let ok = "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";
        assert!(gh_crc(ok));
        assert!(!gh_crc(&ok.replace("Body", "Bodx")), "a changed body must fail the checksum");
        assert!(!gh_crc(&ok.replace("1wyG18", "1wyG19")), "a changed checksum must fail");
        assert!(!gh_crc("ghp_x"));
        assert_eq!(github_token("ghp", "SyntheticGithubTokenBody012345"), ok);
    }

    #[test]
    fn gitlab_routable_checksum() {
        let head = "glpat-SyntheticRoutablePayload.01.0w1c2d3e4";
        let tok = format!("{head}{}", encode_base(u64::from(crc32fast::hash(head.as_bytes())), B36, 7));
        assert!(gl_routable(&tok));
        let mut bad: Vec<char> = tok.chars().collect();
        let k = bad.len() - 1;
        bad[k] = if bad[k] == '0' { '1' } else { '0' };
        assert!(!gl_routable(&bad.into_iter().collect::<String>()));
        assert!(!gl_routable("short"));
    }

    #[test]
    fn discord_checks_the_user_id_segment() {
        // base64("123456789012345678") = MTIzNDU2Nzg5MDEyMzQ1Njc4 (a numeric user id of 18 digits)
        assert!(discord("MTIzNDU2Nzg5MDEyMzQ1Njc4.GzXy1a.Synthetic"));
        // base64("hello world!") is not a numeric id
        assert!(!discord("aGVsbG8gd29ybGQh.GzXy1a.Synthetic"));
    }
}
