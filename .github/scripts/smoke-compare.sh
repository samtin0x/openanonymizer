#!/usr/bin/env bash
# Compare a binding's smoke output (stdin) with the committed expectation, byte for byte.
# Usage: <binding smoke command> | .github/scripts/smoke-compare.sh LABEL [EXPECTED]
# Carriage returns are dropped first: Python on Windows writes CRLF in text mode, and JSON never holds a raw CR.
set -euo pipefail
label=${1:?label}
expected=${2:-bindings/smoke/expected.jsonl}
actual=$(mktemp)
tr -d '\r' > "$actual"
if cmp -s "$actual" "$expected"; then
  echo "$label: byte-identical to $expected ($(wc -l < "$expected" | tr -d ' ') lines)"
else
  echo "::error title=$label smoke mismatch::$label output differs from $expected"
  diff -u "$expected" "$actual" | head -n 60 || true
  exit 1
fi
