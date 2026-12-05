//! The WASM size budget (docs/design.md, WASM section): every module given must be at most [`RAW_BUDGET`] bytes, and at
//! most [`GZIP_BUDGET`] bytes compressed with `gzip -9`, the level the size report and the budget use.
use std::path::Path;
use std::process::Command;

/// The most bytes of a WASM module.
pub(crate) const RAW_BUDGET: u64 = 4_500_000;
/// The most bytes of a WASM module compressed with `gzip -9`.
pub(crate) const GZIP_BUDGET: u64 = 1_500_000;

/// The size of `path` compressed with `gzip -9`.
fn gzip_size(path: &Path) -> Result<u64, String> {
    let out = Command::new("gzip")
        .args(["-9", "-c", "--"])
        .arg(path)
        .output()
        .map_err(|e| format!("gzip: {e} (the size check needs gzip on the PATH)"))?;
    if !out.status.success() {
        return Err(format!("gzip {}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout.len() as u64)
}

/// Check each module of `args` (by default the web package's) against the budget, printing its sizes.
pub(crate) fn wasm_size_cmd(args: Vec<String>) -> Result<(), String> {
    let paths: Vec<String> = if args.is_empty() {
        vec![crate::root().join("bindings/wasm/pkg-web/openanonymizer_bg.wasm").to_string_lossy().into_owned()]
    } else {
        args
    };
    let mut over = vec![];
    for p in &paths {
        let path = Path::new(p);
        let raw = std::fs::metadata(path).map_err(|e| format!("{p}: {e} (build it with wasm-pack first)"))?.len();
        let gz = gzip_size(path)?;
        println!(
            "{p}: {raw} bytes (budget {RAW_BUDGET}), {gz} gzip -9 (budget {GZIP_BUDGET}, {} left)",
            GZIP_BUDGET.saturating_sub(gz)
        );
        if raw > RAW_BUDGET || gz > GZIP_BUDGET {
            over.push(p.clone());
        }
    }
    if over.is_empty() {
        Ok(())
    } else {
        Err(format!("over the WASM size budget (docs/design.md, WASM section): {}", over.join(", ")))
    }
}
