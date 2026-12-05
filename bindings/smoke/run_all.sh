#!/usr/bin/env bash
# Build every binding and check that each returns JSON byte-identical to the Rust engine on the smoke texts, with
# numbered placeholders, with keyed ones (the synthetic key bindings/smoke/placeholder.key) and with surrogates
# under that key: their results, and their releases, mappings, manifest and chat result
# (bindings/smoke/expected_release_surrogate.jsonl, which crates/openanonymizer-core/tests/smoke.rs checks for the
# core).
#
# Usage (from anywhere):  bindings/smoke/run_all.sh [python|wasm|node|go ...]   (default: all four)
#
# Needs: cargo, python3 (maturin is installed into .venv), wasm-pack, node, go, cbindgen. MATURIN_VERSION (as in
# CI) pins the maturin it installs; without it, any maturin 1.x from 1.5 on.
# The expected output bindings/smoke/expected.jsonl is checked, never rewritten: after a deliberate engine change,
# regenerate it with `openanonymizer json bindings/smoke/texts.json > bindings/smoke/expected.jsonl` and review it;
# likewise bindings/smoke/expected_keyed.jsonl with `openanonymizer json --placeholder-key-file
# bindings/smoke/placeholder.key bindings/smoke/texts.json`, and bindings/smoke/expected_surrogate.jsonl with the
# same and `--replace surrogate --with-originals`.
set -euo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
T=bindings/smoke/texts.json
E=bindings/smoke/expected.jsonl
K=bindings/smoke/placeholder.key
EK=bindings/smoke/expected_keyed.jsonl
ES=bindings/smoke/expected_surrogate.jsonl
ER=bindings/smoke/expected_release_surrogate.jsonl
M=bindings/smoke/messages.json
TMP=$(mktemp -d "${TMPDIR:-/tmp}/openanonymizer-smoke.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
WHICH=("$@")
[[ ${#WHICH[@]} -eq 0 ]] && WHICH=(python wasm node go)
fail=0

check() { # name output [expected]
  local want=${3:-$E}
  if cmp -s "$2" "$want"; then echo "$1: identical"; else echo "$1: DIFFERENT"; diff "$2" "$want" | head -5; fail=1; fi
}

cargo build --release --locked -p openanonymizer-cli
./target/release/openanonymizer json "$T" > "$TMP/core.jsonl"
check core "$TMP/core.jsonl"
./target/release/openanonymizer json --placeholder-key-file "$K" "$T" > "$TMP/core_keyed.jsonl"
check "core keyed" "$TMP/core_keyed.jsonl" "$EK"
./target/release/openanonymizer json --replace surrogate --with-originals --placeholder-key-file "$K" "$T" > "$TMP/core_surrogate.jsonl"
check "core surrogate" "$TMP/core_surrogate.jsonl" "$ES"

for b in "${WHICH[@]}"; do
  case $b in
    python)
      [[ -x .venv/bin/python ]] || python3 -m venv .venv
      maturin=maturin${MATURIN_VERSION:+==$MATURIN_VERSION}
      [[ -n ${MATURIN_VERSION:-} ]] || maturin="maturin>=1.5,<2"
      .venv/bin/python -m pip -q install "$maturin"
      (cd bindings/python && VIRTUAL_ENV="$ROOT/.venv" PATH="$ROOT/.venv/bin:$PATH" maturin develop --release -q)
      .venv/bin/python bindings/python/tests/smoke.py "$T" > "$TMP/python.jsonl"
      check python "$TMP/python.jsonl"
      .venv/bin/python bindings/python/tests/smoke.py "$T" "$K" > "$TMP/python_keyed.jsonl"
      check "python keyed" "$TMP/python_keyed.jsonl" "$EK"
      .venv/bin/python bindings/python/tests/smoke.py "$T" "$K" surrogate > "$TMP/python_surrogate.jsonl"
      check "python surrogate" "$TMP/python_surrogate.jsonl" "$ES"
      .venv/bin/python bindings/python/tests/smoke.py "$T" "$K" release "$M" > "$TMP/python_release.jsonl"
      check "python release" "$TMP/python_release.jsonl" "$ER"
      ;;
    wasm)
      (cd bindings/wasm \
        && wasm-pack build --release --target web --out-dir pkg-web --out-name openanonymizer \
        && wasm-pack build --release --target nodejs --out-dir pkg-node --out-name openanonymizer)
      node tools/set_wasm_package_name.js bindings/wasm/pkg-web bindings/wasm/pkg-node
      node bindings/smoke/smoke_wasm_node.js "$T" > "$TMP/wasm.jsonl"
      check wasm "$TMP/wasm.jsonl"
      node bindings/smoke/smoke_wasm_node.js "$T" "$K" 2>/dev/null > "$TMP/wasm_keyed.jsonl"
      check "wasm keyed" "$TMP/wasm_keyed.jsonl" "$EK"
      node bindings/smoke/smoke_wasm_node.js "$T" "$K" surrogate 2>/dev/null > "$TMP/wasm_surrogate.jsonl"
      check "wasm surrogate" "$TMP/wasm_surrogate.jsonl" "$ES"
      node bindings/smoke/smoke_wasm_node.js "$T" "$K" release "$M" 2>/dev/null > "$TMP/wasm_release.jsonl"
      check "wasm release" "$TMP/wasm_release.jsonl" "$ER"
      raw=$(wc -c < bindings/wasm/pkg-node/openanonymizer_bg.wasm)
      gz=$(gzip -9 -c bindings/wasm/pkg-node/openanonymizer_bg.wasm | wc -c)
      echo "wasm size: $raw bytes raw, $gz bytes gzip"
      ;;
    node)
      cargo build --release --locked -p openanonymizer-node
      lib=target/release/libopenanonymizer_node.dylib
      [[ -f $lib ]] || lib=target/release/libopenanonymizer_node.so
      cp "$lib" bindings/node/openanonymizer.node
      node bindings/smoke/smoke_node.js "$T" > "$TMP/node.jsonl"
      check node "$TMP/node.jsonl"
      node bindings/smoke/smoke_node.js "$T" "$K" > "$TMP/node_keyed.jsonl"
      check "node keyed" "$TMP/node_keyed.jsonl" "$EK"
      node bindings/smoke/smoke_node.js "$T" "$K" surrogate > "$TMP/node_surrogate.jsonl"
      check "node surrogate" "$TMP/node_surrogate.jsonl" "$ES"
      node bindings/smoke/smoke_node.js "$T" "$K" release "$M" > "$TMP/node_release.jsonl"
      check "node release" "$TMP/node_release.jsonl" "$ER"
      ;;
    go)
      cargo build --release --locked -p openanonymizer-c
      cbindgen --quiet --config bindings/c/cbindgen.toml --crate openanonymizer-c --output "$TMP/openanonymizer.h"
      if ! cmp -s "$TMP/openanonymizer.h" bindings/c/openanonymizer.h; then
        echo "c header: bindings/c/openanonymizer.h is stale; regenerate it with cbindgen (see bindings/c/cbindgen.toml)"
        fail=1
      fi
      (cd bindings/go && go vet ./... && go test ./...)
      (cd bindings/go && go run ./cmd/smoke "$ROOT/$T") > "$TMP/go.jsonl"
      check go "$TMP/go.jsonl"
      (cd bindings/go && go run ./cmd/smoke "$ROOT/$T" "$ROOT/$K") > "$TMP/go_keyed.jsonl"
      check "go keyed" "$TMP/go_keyed.jsonl" "$EK"
      (cd bindings/go && go run ./cmd/smoke "$ROOT/$T" "$ROOT/$K" surrogate) > "$TMP/go_surrogate.jsonl"
      check "go surrogate" "$TMP/go_surrogate.jsonl" "$ES"
      (cd bindings/go && go run ./cmd/smoke "$ROOT/$T" "$ROOT/$K" release "$ROOT/$M") > "$TMP/go_release.jsonl"
      check "go release" "$TMP/go_release.jsonl" "$ER"
      ;;
    *) echo "unknown binding $b (python, wasm, node, go)" >&2; exit 2 ;;
  esac
done
exit $fail
