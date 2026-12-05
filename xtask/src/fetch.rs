//! Downloads with `curl` (as `tools/gen_phone_metadata.sh` does), so the xtask needs no HTTP client.
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::process::Command;

/// The lower-case hex SHA-256 of `bytes`.
fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::with_capacity(64), |mut s, b| {
        write!(s, "{b:02x}").expect("writing to a String");
        s
    })
}

/// The body of `url` and its HTTP status; following redirects. A status other than 2xx is not an error here.
pub(crate) fn get(url: &str, user_agent: Option<&str>, timeout_secs: u32) -> Result<(u32, Vec<u8>), String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sSL", "--max-time", &timeout_secs.to_string(), "-w", "\n%{http_code}"]);
    if let Some(agent) = user_agent {
        cmd.args(["-A", agent]);
    }
    let out = cmd.arg(url).output().map_err(|e| format!("curl {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl {url}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut body = out.stdout;
    let at = body.iter().rposition(|&b| b == b'\n').ok_or_else(|| format!("curl {url}: no status"))?;
    let status = std::str::from_utf8(&body[at + 1..])
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| format!("curl {url}: no status"))?;
    body.truncate(at);
    Ok((status, body))
}

/// The text of a pinned upstream file: its download must succeed and have the SHA-256 `sha256`.
pub(crate) fn pinned(url: &str, sha256: &str) -> Result<String, String> {
    let (status, body) = get(url, None, 300)?;
    if status != 200 {
        return Err(format!("{url}: HTTP {status}"));
    }
    let got = sha256_hex(&body);
    if got != sha256 {
        return Err(format!("{url} has SHA-256 {got}, expected {sha256}"));
    }
    String::from_utf8(body).map_err(|e| format!("{url}: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha256_is_lower_case_hex() {
        assert_eq!(super::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
