//! `release-check`, `version` and `package-locks`.
//!
//! One version covers every package. It lives in `[workspace.package]` of `Cargo.toml` and is repeated in the
//! internal `[workspace.dependencies]` entries, the workspace entries of `Cargo.lock`, `bindings/node/package.json`
//! and its `package-lock.json`; the Python package takes it from Cargo (pyproject: dynamic version), the WASM
//! package from its crate and the Go module from the tag `bindings/go/vX.Y.Z`. release-please updates all of these
//! in its release pull request (`.github/release-please-config.json`, `extra-files`). CI runs the check on every pull
//! request, and the release workflow runs it with the tag before it builds anything (docs/releasing.md).
//!
//! The package locks are the third safety switch of docs/releasing.md: `publish = false` in a published crate,
//! `"private": true` in `bindings/node/package.json` and `pkg.private = true` in `tools/set_wasm_package_name.js`.
use crate::{no_more_args, read, read_json, read_toml, root, take_flag, take_option};
use regex::Regex;
use std::path::Path;

/// The crates of the workspace that others depend on, with their version in `[workspace.dependencies]` (the
/// `openanonymizer` facade is not one: no member depends on it).
const INTERNAL: [&str; 3] = ["openanonymizer-core", "openanonymizer-model", "openanonymizer-stdnum"];

/// The string at `keys` inside a TOML table.
fn toml_str<'a>(table: &'a toml::Table, keys: &[&str]) -> Option<&'a str> {
    let (last, path) = keys.split_last()?;
    let mut t = table;
    for k in path {
        t = t.get(*k)?.as_table()?;
    }
    t.get(*last)?.as_str()
}

/// The workspace version, from `[workspace.package]`.
pub(crate) fn workspace_version(root: &Path) -> Result<String, String> {
    let cargo = read_toml(&root.join("Cargo.toml"))?;
    toml_str(&cargo, &["workspace", "package", "version"])
        .map(str::to_owned)
        .ok_or_else(|| "Cargo.toml: no [workspace.package] version".to_owned())
}

/// Every place a version is written: (location, version), in a fixed order.
fn versions(root: &Path) -> Result<Vec<(String, String)>, String> {
    let missing = |what: &str| format!("{what}: no version");
    let cargo = read_toml(&root.join("Cargo.toml"))?;
    let mut out = vec![("Cargo.toml [workspace.package]".to_owned(), workspace_version(root)?)];
    for name in INTERNAL {
        let at = format!("Cargo.toml [workspace.dependencies] {name}");
        let v = toml_str(&cargo, &["workspace", "dependencies", name, "version"]).ok_or_else(|| missing(&at))?;
        out.push((at, v.to_owned()));
    }
    // the workspace members are the Cargo.lock entries without a `source` (registry and git packages have one)
    let lock = read_toml(&root.join("Cargo.lock"))?;
    for pkg in lock.get("package").and_then(toml::Value::as_array).into_iter().flatten() {
        let Some(pkg) = pkg.as_table() else { continue };
        if pkg.contains_key("source") {
            continue;
        }
        let name = toml_str(pkg, &["name"]).unwrap_or("?");
        let at = format!("Cargo.lock {name}");
        out.push((at.clone(), toml_str(pkg, &["version"]).ok_or_else(|| missing(&at))?.to_owned()));
    }
    let node = read_json(&root.join("bindings/node/package.json"))?;
    let node_lock = read_json(&root.join("bindings/node/package-lock.json"))?;
    for (at, v) in [
        ("bindings/node/package.json", &node["version"]),
        ("bindings/node/package-lock.json", &node_lock["version"]),
        ("bindings/node/package-lock.json packages[\"\"]", &node_lock["packages"][""]["version"]),
    ] {
        out.push((at.to_owned(), v.as_str().ok_or_else(|| missing(at))?.to_owned()));
    }
    Ok(out)
}

/// The version a release tag names: `vX.Y.Z[-pre]` or `bindings/go/vX.Y.Z[-pre]`.
fn tag_version(tag: &str) -> Option<&str> {
    let re = Regex::new(r"^(?:bindings/go/)?v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$").expect("a valid pattern");
    re.captures(tag).and_then(|c| c.get(1)).map(|m| m.as_str())
}

/// Whether `line` is the heading of `version`'s changelog section: release-please's `## [X.Y.Z](link) (date)`
/// and, for the first release, `## X.Y.Z (date)`, as well as `## [X.Y.Z] - date` (or the same at level 3).
fn is_section_heading(line: &str, version: &str) -> bool {
    let Some(rest) = line.strip_prefix("## ").or_else(|| line.strip_prefix("### ")) else { return false };
    let after = match rest.strip_prefix('[') {
        Some(bracketed) => bracketed.strip_prefix(version).and_then(|r| r.strip_prefix(']')),
        None => rest.strip_prefix(version),
    };
    after.is_some_and(|r| r.chars().next().is_none_or(|c| c.is_whitespace() || c == '('))
}

/// Whether `line` ends a section: a level-2 heading, or a level-3 heading of another version.
fn ends_section(line: &str) -> bool {
    line.starts_with("## ")
        || line
            .strip_prefix("### ")
            .is_some_and(|r| r.strip_prefix('[').unwrap_or(r).starts_with(|c: char| c.is_ascii_digit()))
}

/// The changelog section of `version`, trimmed, if the changelog has one.
fn changelog_section(changelog: &str, version: &str) -> Option<String> {
    let mut lines = changelog.lines().skip_while(|l| !is_section_heading(l, version));
    lines.next()?;
    let body: Vec<&str> = lines.take_while(|l| !ends_section(l)).collect();
    Some(body.join("\n").trim().to_owned())
}

/// The release check: one version everywhere, and with a tag, the tag's version and its changelog section.
fn release_check(tag: Option<&str>) -> Result<(), String> {
    let root = root();
    let found = versions(&root)?;
    for (at, v) in &found {
        println!("{v:12} {at}");
    }
    let version = &found[0].1;
    if found.iter().any(|(_, v)| v != version) {
        return Err("the versions differ; release-please keeps them in step (.github/release-please-config.json, \
                    extra-files): make every location above carry the same version"
            .into());
    }
    if let Some(tag) = tag {
        let named = tag_version(tag)
            .ok_or_else(|| format!("tag {tag} is not of the form vX.Y.Z[-pre] or bindings/go/vX.Y.Z[-pre]"))?;
        if named != version {
            return Err(format!("tag {tag} does not match version {version}"));
        }
        if changelog_section(&read(&root.join("CHANGELOG.md"))?, version).is_none() {
            return Err(format!("CHANGELOG.md has no section for {version}"));
        }
    }
    println!("ok: version {version}");
    Ok(())
}

pub(crate) fn release_check_cmd(mut args: Vec<String>) -> Result<(), String> {
    let tag = take_option(&mut args, "--tag")?;
    no_more_args(&args)?;
    release_check(tag.as_deref())
}

/// The crates a crates.io release publishes, each of which must not say `publish = false`.
const PUBLISHED_CRATES: [&str; 5] =
    ["openanonymizer-stdnum", "openanonymizer-model", "openanonymizer-core", "openanonymizer", "openanonymizer-cli"];

/// The package locks still on in the selected channels, each as a message.
fn package_locks(root: &Path, crates: bool, npm: bool) -> Result<Vec<String>, String> {
    let mut on = Vec::new();
    if crates {
        for name in PUBLISHED_CRATES {
            let manifest = read_toml(&root.join(format!("crates/{name}/Cargo.toml")))?;
            let publish = manifest.get("package").and_then(|p| p.get("publish"));
            if publish.and_then(toml::Value::as_bool) == Some(false) {
                on.push(format!("crates/{name}/Cargo.toml has publish = false"));
            }
        }
    }
    if npm {
        if read_json(&root.join("bindings/node/package.json"))?.get("private") == Some(&serde_json::Value::Bool(true)) {
            on.push("bindings/node/package.json has \"private\": true".to_owned());
        }
        let re = Regex::new(r"(?m)^\s*pkg\.private\s*=\s*true").expect("a valid pattern");
        if re.is_match(&read(&root.join("tools/set_wasm_package_name.js"))?) {
            on.push("tools/set_wasm_package_name.js sets pkg.private = true".to_owned());
        }
    }
    Ok(on)
}

/// `package-locks`: a real release fails in its plan, before any build or approval, when a channel it publishes
/// is still locked.
pub(crate) fn package_locks_cmd(mut args: Vec<String>) -> Result<(), String> {
    let crates = take_flag(&mut args, "--crates");
    let npm = take_flag(&mut args, "--npm");
    no_more_args(&args)?;
    let on = package_locks(&root(), crates, npm)?;
    for lock in &on {
        println!("::error::{lock} (see 'Safety switches' in docs/releasing.md)");
    }
    if on.is_empty() {
        Ok(())
    } else {
        Err("a selected channel's package lock is still on".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANGELOG: &str = "# Changelog\n\n## [0.2.0](https://example.org/compare) (2030-02-14)\n\n### Features\n\n\
                             * two\n\n## 0.1.0 (2030-01-09)\n\n* one\n";

    #[test]
    fn a_section_ends_at_the_next_version() {
        assert_eq!(changelog_section(CHANGELOG, "0.2.0").as_deref(), Some("### Features\n\n* two"));
        assert_eq!(changelog_section(CHANGELOG, "0.1.0").as_deref(), Some("* one"));
        assert_eq!(changelog_section(CHANGELOG, "0.1"), None, "a prefix of a version is not the version");
        assert_eq!(changelog_section("## [1.0.0] - 2030-03-21\n", "1.0.0").as_deref(), Some(""));
    }

    #[test]
    fn tags_name_a_version() {
        assert_eq!(tag_version("v0.1.0"), Some("0.1.0"));
        assert_eq!(tag_version("bindings/go/v1.2.3-rc.1"), Some("1.2.3-rc.1"));
        assert_eq!(tag_version("0.1.0"), None);
        assert_eq!(tag_version("v0.1"), None);
    }

    #[test]
    fn the_repository_versions_agree() {
        let found = versions(&root()).unwrap();
        assert!(found.len() > 6, "{found:?}");
        assert!(found.iter().all(|(_, v)| *v == found[0].1), "{found:?}");
    }
}
