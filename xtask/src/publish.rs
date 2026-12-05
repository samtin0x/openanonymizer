//! `crates-publish`: publish the workspace's publishable crates to crates.io in dependency order.
//!
//! Wraps `cargo publish --workspace` (Cargo 1.90 or later orders the packages and waits for each to appear in the
//! index) and excludes every crate whose version is already on crates.io, so a re-run after a partial failure
//! resumes instead of failing on "crate version already exists". Crates with `publish = false` are skipped by
//! Cargo.
//!
//! - `--plan` only reports what would be published, and writes `todo=true|false` to `$GITHUB_OUTPUT` when it is
//!   set, so the workflow can skip authentication when there is nothing to publish.
//! - `--no-verify` uploads without the verification build; the workflow runs `--dry-run` first, without
//!   credentials, so no build script ever runs with the registry token in its environment.
//!
//! Authentication: `CARGO_REGISTRY_TOKEN` in the environment (from trusted publishing or a secret).
use crate::{fetch, no_more_args, take_flag};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::io::Write as _;
use std::process::{Command, ExitCode};

const USER_AGENT: &str = "release-ci (cargo publish helper; https://github.com/rust-lang/crates.io-index)";

/// The path of a crate's file in the sparse index.
fn index_path(name: &str) -> String {
    let n = name.to_lowercase();
    match n.chars().count() {
        len @ (1 | 2) => format!("{len}/{n}"),
        3 => format!("3/{}/{n}", &n[..1]),
        _ => format!("{}/{}/{n}", &n[..2], &n[2..4]),
    }
}

/// The versions of `name` on crates.io (none for a crate it does not know).
fn published_versions(name: &str) -> Result<HashSet<String>, String> {
    let url = format!("https://index.crates.io/{}", index_path(name));
    let (status, body) = fetch::get(&url, Some(USER_AGENT), 30)?;
    match status {
        // the sparse index answers 404 (or 403 behind the CDN) for unknown crates
        403 | 404 => return Ok(HashSet::new()),
        200..=299 => {}
        _ => return Err(format!("{url}: HTTP {status}")),
    }
    let body = String::from_utf8(body).map_err(|e| format!("{url}: {e}"))?;
    body.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let entry: Value = serde_json::from_str(l).map_err(|e| format!("{url}: {e}"))?;
            entry["vers"].as_str().map(str::to_owned).ok_or_else(|| format!("{url}: an entry without vers"))
        })
        .collect()
}

fn set_output(todo: bool) -> Result<(), String> {
    let Some(path) = std::env::var_os("GITHUB_OUTPUT").filter(|p| !p.is_empty()) else { return Ok(()) };
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("$GITHUB_OUTPUT: {e}"))?;
    writeln!(out, "todo={todo}").map_err(|e| format!("$GITHUB_OUTPUT: {e}"))
}

/// The workspace members that may be published (`publish = false` is reported as an empty registry list, an
/// absent `publish` as null): (name, version), in `cargo metadata` order.
fn publishable() -> Result<Vec<(String, String)>, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let members: BTreeSet<&str> =
        meta["workspace_members"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut found = Vec::new();
    for p in meta["packages"].as_array().into_iter().flatten() {
        let in_workspace = p["id"].as_str().is_some_and(|id| members.contains(id));
        let unpublishable = p["publish"].as_array().is_some_and(Vec::is_empty);
        if in_workspace && !unpublishable {
            let field = |k: &str| p[k].as_str().map(str::to_owned).ok_or_else(|| format!("cargo metadata: no {k}"));
            found.push((field("name")?, field("version")?));
        }
    }
    Ok(found)
}

pub(crate) fn crates_publish_cmd(mut args: Vec<String>) -> Result<ExitCode, String> {
    let dry_run = take_flag(&mut args, "--dry-run");
    let plan = take_flag(&mut args, "--plan");
    let no_verify = take_flag(&mut args, "--no-verify");
    no_more_args(&args)?;
    let publishable = publishable()?;
    if publishable.is_empty() {
        println!("::notice::no publishable crates in the workspace (all have publish = false); nothing to do");
        set_output(false)?;
        return Ok(ExitCode::SUCCESS);
    }

    let mut exclude = Vec::new();
    for (name, version) in &publishable {
        if published_versions(name)?.contains(version) {
            println!("{name} {version}: already on crates.io, skipping");
            exclude.push(name.as_str());
        } else {
            println!("{name} {version}: to publish");
        }
    }
    if exclude.len() == publishable.len() {
        println!("every publishable crate is already on crates.io; nothing to do");
        set_output(false)?;
        return Ok(ExitCode::SUCCESS);
    }
    set_output(true)?;
    if plan {
        return Ok(ExitCode::SUCCESS);
    }

    let mut cmd = vec!["publish", "--workspace", "--locked"];
    for name in exclude {
        cmd.extend(["--exclude", name]);
    }
    if dry_run {
        cmd.push("--dry-run");
    }
    if no_verify {
        cmd.push("--no-verify");
    }
    println!("+ cargo {}", cmd.join(" "));
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let status = Command::new("cargo").args(&cmd).status().map_err(|e| format!("cargo publish: {e}"))?;
    // cargo's own exit status (1 if it was ended by a signal)
    Ok(ExitCode::from(status.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1)))
}

#[cfg(test)]
mod tests {
    use super::index_path;

    #[test]
    fn index_paths_follow_the_name_length() {
        assert_eq!(index_path("a"), "1/a");
        assert_eq!(index_path("ab"), "2/ab");
        assert_eq!(index_path("Abc"), "3/a/abc");
        assert_eq!(index_path("openanonymizer-core"), "op/en/openanonymizer-core");
    }
}
