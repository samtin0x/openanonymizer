//! `vendor-go-module`: make `bindings/go` consumable with `go get` by vendoring the prebuilt C ABI into the module.
//!
//! On main the cgo preamble links the developer build (`${SRCDIR}/../../target/release/libopenanonymizer.a`) and
//! includes the header from `${SRCDIR}/../c`. Neither path exists inside a Go module zip, which only holds the files
//! under `bindings/go`. For the release tag `bindings/go/vX.Y.Z` this task, run on a throwaway commit:
//!
//! - copies the header to `bindings/go/include/<header>`;
//! - copies each static library to `bindings/go/lib/<goos>_<goarch>/<libname>.a`;
//! - rewrites the preamble: `-I${SRCDIR}/...` becomes `-I${SRCDIR}/include`, and the unconditional
//!   `#cgo LDFLAGS: ${SRCDIR}/.../lib<name>.a <flags>` line becomes one `#cgo <goos>,<goarch> LDFLAGS:` line per
//!   vendored platform (the trailing flags such as `-lm` are kept).
//!
//! Usage: `cargo xtask vendor-go-module --module bindings/go --header PATH --lib linux_amd64=PATH [--lib ...]`
use crate::{no_more_args, take_option};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// GitHub rejects files over 100 MB in a pushed commit.
const MAX_FILE_BYTES: u64 = 95 * 1024 * 1024;
const PLATFORMS: [&str; 5] = ["darwin_amd64", "darwin_arm64", "linux_amd64", "linux_arm64", "windows_amd64"];

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(drop).map_err(|e| format!("copy {} to {}: {e}", from.display(), to.display()))
}

fn mkdir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// The `--lib GOOS_GOARCH=PATH` options, by platform (a repeated platform keeps its last path).
fn libs(specs: &[String]) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut libs = BTreeMap::new();
    for spec in specs {
        let (plat, path) = spec.split_once('=').unwrap_or((spec, ""));
        if !PLATFORMS.contains(&plat) || path.is_empty() {
            return Err(format!("--lib {spec:?}: expected one of {PLATFORMS:?}=PATH"));
        }
        let p = PathBuf::from(path);
        let meta = std::fs::metadata(&p).ok().filter(std::fs::Metadata::is_file);
        let Some(meta) = meta else { return Err(format!("--lib {spec:?}: {} does not exist", p.display())) };
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!(
                "{} is {} bytes, over the {MAX_FILE_BYTES}-byte limit for a git blob",
                p.display(),
                meta.len()
            ));
        }
        libs.insert(plat.to_owned(), p);
    }
    Ok(libs)
}

/// The Go source with its cgo preamble pointed at the vendored files, or None if it has no line to rewrite.
fn rewrite(src: &str, lib_name: &str, plats: &[&str]) -> Result<Option<String>, String> {
    let cflags = Regex::new(r"^(#cgo(?:\s+[\w,!]+)?\s+CFLAGS:.*?)-I\$\{SRCDIR\}/\S+(.*)$").expect("a valid pattern");
    // an LDFLAGS line without a build constraint that links a static library through ${SRCDIR}
    let ldflags = Regex::new(r"^#cgo\s+LDFLAGS:\s*\$\{SRCDIR\}/(?P<path>\S+?/(?P<lib>lib[\w-]+\.a))(?P<rest>.*)$")
        .expect("a valid pattern");
    let mut out = String::with_capacity(src.len());
    let mut changed = false;
    for line in src.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let nl = &line[body.len()..];
        if let Some(m) = ldflags.captures(body) {
            if &m["lib"] != lib_name {
                return Err(format!("links {}, but the vendored library is {lib_name}", &m["lib"]));
            }
            for plat in plats {
                let (goos, goarch) = plat.split_once('_').expect("a platform is GOOS_GOARCH");
                let rest = &m["rest"];
                write!(out, "#cgo {goos},{goarch} LDFLAGS: ${{SRCDIR}}/lib/{plat}/{lib_name}{rest}{nl}")
                    .expect("writing to a String");
            }
            changed = true;
        } else if let Some(c) = cflags.captures(body) {
            write!(out, "{}-I${{SRCDIR}}/include{}{nl}", &c[1], &c[2]).expect("writing to a String");
            changed = true;
        } else {
            out.push_str(line);
        }
    }
    if !changed {
        return Ok(None);
    }
    let stale: Vec<&str> = out.lines().filter(|l| l.starts_with("#cgo") && l.contains("${SRCDIR}/..")).collect();
    if !stale.is_empty() {
        return Err(format!("cgo lines still point outside the module after the rewrite: {stale:?}"));
    }
    Ok(Some(out))
}

pub(crate) fn vendor_cmd(mut args: Vec<String>) -> Result<(), String> {
    let module = take_option(&mut args, "--module")?.ok_or("--module is required")?;
    let header = take_option(&mut args, "--header")?.ok_or("--header is required")?;
    let mut specs = Vec::new();
    while let Some(spec) = take_option(&mut args, "--lib")? {
        specs.push(spec);
    }
    if specs.is_empty() {
        return Err("--lib is required".into());
    }
    no_more_args(&args)?;
    vendor(Path::new(&module), Path::new(&header), &libs(&specs)?)
}

fn vendor(module: &Path, header: &Path, libs: &BTreeMap<String, PathBuf>) -> Result<(), String> {
    let include = module.join("include");
    mkdir(&include)?;
    let header_name = header.file_name().ok_or_else(|| format!("{}: not a file", header.display()))?;
    copy(header, &include.join(header_name))?;

    let lib_names: BTreeSet<_> = libs.values().filter_map(|p| p.file_name()).collect();
    let lib_name = match lib_names.iter().collect::<Vec<_>>()[..] {
        [name] => name.to_str().ok_or("the library name is not UTF-8")?,
        _ => return Err(format!("expected one library name across platforms, got {lib_names:?}")),
    };
    for (plat, p) in libs {
        let dest = module.join("lib").join(plat);
        mkdir(&dest)?;
        copy(p, &dest.join(lib_name))?;
    }

    let mut sources: Vec<PathBuf> = std::fs::read_dir(module)
        .map_err(|e| format!("{}: {e}", module.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            // the files glob("*.go") finds, without the tests
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let go = p.extension().is_some_and(|e| e == "go") && !name.starts_with('.');
            go && !name.ends_with("_test.go") && p.is_file()
        })
        .collect();
    sources.sort();
    let plats: Vec<&str> = libs.keys().map(String::as_str).collect();
    let mut rewritten = 0;
    for go in &sources {
        let src = crate::read(go)?;
        let new = rewrite(&src, lib_name, &plats).map_err(|e| format!("{}: {e}", go.display()))?;
        if let Some(new) = new {
            std::fs::write(go, new).map_err(|e| format!("{}: {e}", go.display()))?;
            rewritten += 1;
            println!("rewrote the cgo preamble of {}", go.display());
        }
    }
    if rewritten == 0 {
        return Err("no `#cgo LDFLAGS: ${SRCDIR}/.../lib*.a` line found in the module; update xtask/src/go_module.rs \
                    together with the Go binding's cgo preamble"
            .into());
    }
    let header_name = header_name.to_string_lossy();
    println!("vendored {lib_name} for {} and {header_name} into {}", plats.join(", "), module.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::rewrite;

    #[test]
    fn the_preamble_points_at_the_vendored_files() {
        let src = "package x\n\n#cgo CFLAGS: -I${SRCDIR}/../c\r\n\
                   #cgo LDFLAGS: ${SRCDIR}/../../target/release/libopenanonymizer.a -lm\n";
        let out = rewrite(src, "libopenanonymizer.a", &["darwin_arm64", "linux_amd64"]).unwrap().unwrap();
        assert_eq!(
            out,
            "package x\n\n#cgo CFLAGS: -I${SRCDIR}/include\r\n\
             #cgo darwin,arm64 LDFLAGS: ${SRCDIR}/lib/darwin_arm64/libopenanonymizer.a -lm\n\
             #cgo linux,amd64 LDFLAGS: ${SRCDIR}/lib/linux_amd64/libopenanonymizer.a -lm\n"
        );
        assert_eq!(rewrite("package x\n", "libopenanonymizer.a", &["linux_amd64"]).unwrap(), None);
        assert!(rewrite(src, "libother.a", &["linux_amd64"]).is_err());
    }
}
