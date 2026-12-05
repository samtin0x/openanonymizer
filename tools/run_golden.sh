#!/usr/bin/env bash
# The golden gate: the engine against the expected outputs of a golden directory, recorded on a corpus that never
# enters the repository. Exits non-zero on any difference in Fast mode, with the strict rule switches or in the chat
# requests.
#
# Usage (from anywhere):
#   OPENANONYMIZER_GOLDEN_DIR=/data/golden tools/run_golden.sh [--corpus PATH]...
#
#   OPENANONYMIZER_GOLDEN_DIR  required: manifest.json (the corpus files and the date), fast.jsonl,
#                              strict.jsonl and messages.jsonl; it holds corpus text, so keep it outside the
#                              repository. With full.jsonl it also checks Full mode,
#                              with the judge model in OPENANONYMIZER_JUDGE_DIR and ONNX Runtime in ORT_DYLIB_PATH
#   --corpus PATH              the corpus files, when they moved since the manifest was written (repeatable)
#
# Without OPENANONYMIZER_GOLDEN_DIR it checks the synthetic fixture of the repository instead. See docs/golden.md.
set -euo pipefail
cd "$(dirname "$0")/.."

DIR=${OPENANONYMIZER_GOLDEN_DIR:-crates/openanonymizer-core/tests/fixtures/golden}
cargo build --release --locked -p openanonymizer-cli
./target/release/openanonymizer golden-check --dir "$DIR" "$@"
