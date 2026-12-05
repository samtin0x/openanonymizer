#!/usr/bin/env bash
# Regenerate crates/openanonymizer-core/src/detectors/phone/plan/data.rs from libphonenumber's metadata.
#
# Usage (from anywhere):  tools/gen_phone_metadata.sh
#
# Downloads resources/PhoneNumberMetadata.xml of the pinned libphonenumber release, checks its SHA-256, runs the
# generator (tools/gen_phone_metadata) and formats the result with rustfmt. Needs cargo, curl and shasum (or
# sha256sum).
#
# The release is the one the frozen phone fixture was recorded from (phonenumbers 9.0.43, the Python release of the
# same metadata; crates/openanonymizer-core/tests/fixtures/README.md). After an upgrade, the fixture test
# (cargo test -p openanonymizer-core --test phone_plan) shows which verdicts the new metadata changes.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=9.0.43
SHA256=5bbfb6f2e63ba1131fc867cd1cf48aa131047772523723a10c230db12fb6e2df
URL=https://raw.githubusercontent.com/google/libphonenumber/v$VERSION/resources/PhoneNumberMetadata.xml
OUT=crates/openanonymizer-core/src/detectors/phone/plan/data.rs

TMP=$(mktemp -d "${TMPDIR:-/tmp}/phone-metadata.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
curl -sSfL -o "$TMP/metadata.xml" "$URL"
if command -v sha256sum >/dev/null; then
  got=$(sha256sum "$TMP/metadata.xml" | cut -d' ' -f1)
else
  got=$(shasum -a 256 "$TMP/metadata.xml" | cut -d' ' -f1)
fi
if [[ $got != "$SHA256" ]]; then
  echo "error: $URL has SHA-256 $got, expected $SHA256" >&2
  exit 1
fi
cargo run -q --release -p gen-phone-metadata -- "$TMP/metadata.xml" "$VERSION" "$OUT"
rustfmt --edition 2021 --config-path .rustfmt.toml "$OUT"
echo "wrote $OUT (libphonenumber $VERSION)"
