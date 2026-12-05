//! Embeds the rule files (`rules/*.toml`) without their comment lines and indentation, which makes every build
//! smaller (the WASM build above all, whose size has a budget: docs/design.md, WASM section). Lines inside a
//! multi-line string stay as they are. A TOML error in an embedded file gives the line in the stripped copy (in
//! `OUT_DIR`), not in the source.
use std::path::Path;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=rules");
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    for entry in fs::read_dir("rules").expect("the rules directory") {
        let path = entry.expect("a rules directory entry").path();
        if path.extension().is_some_and(|e| e == "toml") {
            let src = fs::read_to_string(&path).expect("a rule file in UTF-8");
            let name = path.file_name().expect("a file name");
            fs::write(Path::new(&out).join(name), strip(&src)).expect("OUT_DIR is writable");
        }
    }
}

/// Whether a line is a run of literal strings of a list and nothing else: `'a', 'b',`.
fn is_list_line(line: &str) -> bool {
    let mut rest = line;
    while let Some(r) = rest.strip_prefix('\'') {
        let Some(end) = r.find('\'') else { return false };
        rest = &r[end + 1..];
        rest = rest.strip_prefix(", ").or_else(|| rest.strip_prefix(',')).unwrap_or(rest);
    }
    rest.is_empty()
}

/// `src` without comment lines and leading blanks, outside multi-line strings, and with the blank after each comma
/// of a line of literal strings removed (`'a','b'`).
fn strip(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut in_string = false;
    for line in src.lines() {
        let kept = if in_string { line } else { line.trim_start() };
        if !in_string && (kept.is_empty() || kept.starts_with('#')) {
            continue;
        }
        if !in_string && is_list_line(kept) {
            out.push_str(&kept.replace("', '", "','"));
        } else {
            out.push_str(kept);
        }
        out.push('\n');
        if kept.matches("'''").count() % 2 == 1 || kept.matches("\"\"\"").count() % 2 == 1 {
            in_string = !in_string;
        }
    }
    out
}
