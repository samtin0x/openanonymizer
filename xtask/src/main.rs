//! Repository tasks, run as `cargo xtask <task>` (the alias is in `.cargo/config.toml`).
//!
//! Release (`release.rs`, `publish.rs`, `go_module.rs`; docs/releasing.md):
//!
//! - `release-check [--tag TAG]`: every version string agrees, and with a tag, the tag names that version and
//!   `CHANGELOG.md` has a section for it.
//! - `version`: print the workspace version.
//! - `package-locks [--crates] [--npm]`: fail if a selected channel's package lock is still on.
//! - `crates-publish [--dry-run | --plan] [--no-verify]`: `cargo publish --workspace` without the crates whose
//!   version is already on crates.io.
//! - `vendor-go-module`: vendor the prebuilt C ABI into `bindings/go` for a Go module tag.
//! - `wasm-size [FILE...]`: fail if a built WASM module is over the size budget (`wasm_size.rs`).
//!
//! Generated tables (`ucd.rs`, `gen_unicode.rs`, `gen_stdnum.rs`; CONTRIBUTING.md, "Generated files"):
//!
//! - `gen-unicode [--out PATH]`: `crates/openanonymizer-core/src/text/char_tables.rs`.
//! - `gen-stdnum-tables [--out PATH]`: `crates/openanonymizer-stdnum/src/tables.rs`.
//!
//! The generators download their pinned upstream files with `curl` and check each file's SHA-256.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod fetch;
mod gen_stdnum;
mod gen_unicode;
mod go_module;
mod publish;
mod release;
mod ucd;
mod wasm_size;

const USAGE: &str = "\
Usage:
  cargo xtask release-check [--tag vX.Y.Z]   every version string agrees (and equals the tag, whose
                                             version has a CHANGELOG.md section)
  cargo xtask version                        print the workspace version
  cargo xtask package-locks [--crates] [--npm]
                                             fail if a selected channel's package lock is still on
  cargo xtask crates-publish [--dry-run | --plan] [--no-verify]
                                             publish the crates not yet on crates.io (--plan: only report,
                                             and write todo=true|false to $GITHUB_OUTPUT)
  cargo xtask vendor-go-module --module DIR --header PATH --lib GOOS_GOARCH=PATH [--lib ...]
                                             vendor the C ABI into the Go module (the release tag commit)
  cargo xtask wasm-size [FILE...]            fail if a WASM module (default: the web package's) is over
                                             4,500,000 bytes or 1,500,000 bytes with gzip -9
  cargo xtask gen-unicode [--out PATH]       regenerate the core's Unicode tables
  cargo xtask gen-stdnum-tables [--out PATH] regenerate openanonymizer-stdnum's data tables (--out -: stdout)";

/// The repository root (the parent of this crate).
pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lives in the repository root").to_path_buf()
}

pub(crate) fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub(crate) fn read_toml(path: &Path) -> Result<toml::Table, String> {
    toml::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// The value of an option given as `--name VALUE` or `--name=VALUE`, removing it from `args`.
pub(crate) fn take_option(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|a| a == name || a.strip_prefix(name).is_some_and(|r| r.starts_with('=')))
    else {
        return Ok(None);
    };
    let arg = args.remove(i);
    if let Some(value) = arg.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
        return Ok(Some(value.to_owned()));
    }
    if i < args.len() {
        Ok(Some(args.remove(i)))
    } else {
        Err(format!("{name} needs a value"))
    }
}

/// Whether the flag `name` is in `args`, removing it.
pub(crate) fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != name);
    args.len() != before
}

/// An error for the arguments left over after a task took its own.
pub(crate) fn no_more_args(args: &[String]) -> Result<(), String> {
    match args.first() {
        None => Ok(()),
        Some(a) => Err(format!("unknown argument {a:?}\n{USAGE}")),
    }
}

/// The output path of a generator: `--out PATH`, by default `default` below the repository root.
fn out_path(mut args: Vec<String>, default: &str) -> Result<String, String> {
    let out = take_option(&mut args, "--out")?;
    no_more_args(&args)?;
    Ok(out.unwrap_or_else(|| root().join(default).to_string_lossy().into_owned()))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some((task, rest)) = args.split_first() else { return Err(USAGE.into()) };
    let rest = rest.to_vec();
    match task.as_str() {
        "release-check" => release::release_check_cmd(rest).map(|()| ExitCode::SUCCESS),
        "version" => {
            no_more_args(&rest)?;
            println!("{}", release::workspace_version(&root())?);
            Ok(ExitCode::SUCCESS)
        }
        "package-locks" => release::package_locks_cmd(rest).map(|()| ExitCode::SUCCESS),
        "crates-publish" => publish::crates_publish_cmd(rest),
        "vendor-go-module" => go_module::vendor_cmd(rest).map(|()| ExitCode::SUCCESS),
        "wasm-size" => wasm_size::wasm_size_cmd(rest).map(|()| ExitCode::SUCCESS),
        "gen-unicode" => gen_unicode::generate(&out_path(rest, gen_unicode::DEFAULT_OUT)?).map(|()| ExitCode::SUCCESS),
        "gen-stdnum-tables" => {
            gen_stdnum::generate(&out_path(rest, gen_stdnum::DEFAULT_OUT)?).map(|()| ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
