#!/usr/bin/env bash
# Fetch Microsoft's official ONNX Runtime library for a release target, for the judge model of Full mode, and put
# it in DEST with ONNX Runtime's licence and third-party notices:
#
#   DEST/libonnxruntime.so | libonnxruntime.dylib | onnxruntime.dll
#   DEST/LICENSE-onnxruntime
#   DEST/ThirdPartyNotices-onnxruntime.txt
#
# Usage: .github/scripts/fetch-onnxruntime.sh TARGET DEST
#
# The library comes from Microsoft's `onnxruntime` wheel on PyPI, pinned by URL and SHA-256 below. That is the
# build the judge golden outputs were checked with (docs/modes.md): the official 1.31.1 and 1.32.0 libraries give
# bit-identical scores, while other builds of ONNX Runtime flip decisions. Microsoft publishes no build for musl or for
# Intel macOS at this version; those targets ship without the library (the CLI is then Fast-only unless the
# user points ORT_DYLIB_PATH at a library).
#
# To bump: take the cp312 wheel URLs and their sha256 digests from https://pypi.org/pypi/onnxruntime/VERSION/json,
# check the new version against the judge golden outputs (docs/golden.md), then update docs/modes.md.
set -euo pipefail

target=${1:?usage: fetch-onnxruntime.sh TARGET DEST}
dest=${2:?usage: fetch-onnxruntime.sh TARGET DEST}

version=1.32.0
pypi=https://files.pythonhosted.org/packages
case $target in
  x86_64-unknown-linux-gnu)
    url=$pypi/a3/81/55845186c20cba59f614991f4065dea148e48eeb9749893768c85ce64327/onnxruntime-$version-cp312-cp312-manylinux_2_28_x86_64.whl
    sha256=99e1074c4b2197accd5073052a465361be17b89c093b8ffb6e6bd8f986c52df8
    member=onnxruntime/capi/libonnxruntime.so.$version
    name=libonnxruntime.so
    ;;
  aarch64-unknown-linux-gnu)
    url=$pypi/4a/8f/1e43fb994513c7c7a9c6965272ef89d963c1bd4080993a6267bf913701d1/onnxruntime-$version-cp312-cp312-manylinux_2_28_aarch64.whl
    sha256=e36c187006e7a7c8b8d6d57f1a209dd63f52430dca6c282b177718ad6b841054
    member=onnxruntime/capi/libonnxruntime.so.$version
    name=libonnxruntime.so
    ;;
  aarch64-apple-darwin)
    url=$pypi/6f/a4/480cd367bc135dd9951c89d461cc6af6be9302cd2ce91e231f6cb0e7ee1b/onnxruntime-$version-cp312-cp312-macosx_14_0_arm64.whl
    sha256=d52510bbbcc880c13b826f7d75cdf33ac5cf0bb864d960000fc29ce73f0cb83e
    member=onnxruntime/capi/libonnxruntime.$version.dylib
    name=libonnxruntime.dylib
    ;;
  x86_64-pc-windows-msvc)
    url=$pypi/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-$version-cp312-cp312-win_amd64.whl
    sha256=efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40
    member=onnxruntime/capi/onnxruntime.dll
    name=onnxruntime.dll
    ;;
  *)
    echo "fetch-onnxruntime: Microsoft publishes no ONNX Runtime $version library for $target" >&2
    exit 1
    ;;
esac

sha256_of() {
  if command -v sha256sum > /dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# Print one member of a zip file to stdout.
unzip_member() {
  if command -v unzip > /dev/null; then unzip -p "$1" "$2"; else 7z e -so "$1" "$2"; fi
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
wheel=$work/${url##*/}
curl -fsSL --proto '=https' --tlsv1.2 --retry 3 -o "$wheel" "$url"
got=$(sha256_of "$wheel")
if [[ $got != "$sha256" ]]; then
  echo "fetch-onnxruntime: ${url##*/} has SHA-256 $got, expected $sha256" >&2
  exit 1
fi

mkdir -p "$dest"
unzip_member "$wheel" "$member" > "$dest/$name"
unzip_member "$wheel" onnxruntime/LICENSE > "$dest/LICENSE-onnxruntime"
unzip_member "$wheel" onnxruntime/ThirdPartyNotices.txt > "$dest/ThirdPartyNotices-onnxruntime.txt"
for f in "$name" LICENSE-onnxruntime ThirdPartyNotices-onnxruntime.txt; do
  [[ -s $dest/$f ]] || { echo "fetch-onnxruntime: $f is missing from ${url##*/}" >&2; exit 1; }
done
echo "ONNX Runtime $version for $target: $dest/$name (SHA-256 $(sha256_of "$dest/$name"))"
