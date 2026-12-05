# Contributing

Thanks for helping. This page covers the development setup, the checks every change must pass and the
conventions of the repository. The architecture is described in [docs/design.md](docs/design.md).

## Ground rules

- **The Rust engine is the specification.** Its behaviour is pinned by golden outputs (docs/golden.md): the
  fixture of synthetic texts that `cargo test` checks, and the golden directory of a private corpus that
  `tools/run_golden.sh` checks locally.
- **Behaviour does not change by accident.** The smoke JSON must stay byte-identical and the golden outputs
  unchanged unless the change is deliberate: then update them with `openanonymizer golden-update`, review every
  difference, explain it in the commit and list it in the changelog.
- **No evaluation data in the repository.** Corpora are read from paths at run time. Fixtures, tests, docs and
  comments use self-written synthetic examples only; generated dumps and reports stay outside the repository.
- **Never commit real personal data or live credentials**, even as test input.

## Setup

| Tool | For | Version |
|---|---|---|
| Rust (rustup) | everything | stable; MSRV 1.88 (1.92 for the model, CLI and native binding crates); `rust-toolchain.toml` adds rustfmt, clippy and the wasm32 target |
| Python | Python binding and its tests | 3.11 or later |
| maturin | Python binding | 1.x (installed into `.venv` by the smoke script) |
| Node.js | Node and WASM bindings | 22 or later (`engines` in `bindings/node/package.json`; CI tests 22 and 24) |
| wasm-pack | WASM binding | 0.13 or later |
| Go | Go binding | 1.26 or later |
| cbindgen | C header | 0.29 or later |

```sh
git clone git@github.com:samtin0x/openanonymizer.git && cd openanonymizer
cargo build && cargo test --workspace
python3 -m venv .venv && .venv/bin/pip install "maturin>=1.5,<2"   # only for the Python binding
```

`.venv/` is git-ignored. Each binding builds from its own folder:

```sh
cd bindings/python && ../../.venv/bin/maturin develop --release        # Python, into .venv
cd bindings/node && npm install && npm run build                       # Node.js
cd bindings/wasm && wasm-pack build --release --target web --out-dir pkg-web --out-name openanonymizer \
  && wasm-pack build --release --target nodejs --out-dir pkg-node --out-name openanonymizer \
  && node ../../tools/set_wasm_package_name.js pkg-web pkg-node         # WASM, npm name @openanonymizer/wasm
cargo build --release -p openanonymizer-c && cd bindings/go && go test ./...   # C library, then Go
```

## Checks

Run these before opening a pull request (CI runs the first four and the smoke test):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
bindings/smoke/run_all.sh                 # python, wasm, node, go: byte-identical JSON (or name some of them)
```

Lints are configured once in `[workspace.lints]` of `Cargo.toml`: clippy `all` and `pedantic`, with the few
pedantic lints the workspace allows listed there with their reasons; `.cargo/clippy.toml` limits functions to 60 lines.
Fix the code rather than allowing a lint; an `#[allow]` must be narrow and give its reason
(`#[allow(clippy::lint, reason = "...")]`).

### Tests

`cargo test --workspace` runs the Rust suites: unit tests next to the code of each core module, property tests
(proptest) in `crates/*/tests/properties.rs`, the smoke and pattern checks, the golden fixture
(`crates/openanonymizer-core/tests/golden.rs`), the stdnum and phone-plan fixtures and
`tests/documented_limits.rs`, which pins today's behaviour at the backtrack limit and for large inputs (replace a
test there in the same commit as the fix that changes it). The binding suites run after `bindings/smoke/run_all.sh`
has built each binding:

```sh
.venv/bin/python -m pip install pytest && .venv/bin/python -m pytest bindings/python/tests -q
node --test bindings/node/test/*.test.js
node --test bindings/wasm/tests/*.test.js      # the nodejs package in bindings/wasm/pkg-node
(cd bindings/go && go test -race ./...)
```

Fuzz targets (`fuzz/`, its own workspace, nightly and [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz)):

```sh
cargo +nightly fuzz run analyze-str -- -max_total_time=60    # also c-abi-bytes, messages-json, redact-mapping
cargo check --manifest-path fuzz/Cargo.toml --bins --locked  # what CI checks: the targets build (stable is enough)
```

Test inputs are self-written synthetic values (computed check digits, `example.org` addresses); never use corpus
text, and never commit a fuzz corpus (`fuzz/corpus/` and `fuzz/artifacts/` are git-ignored).

### Golden outputs

With access to the golden directory of a development corpus (never committed):

```sh
OPENANONYMIZER_GOLDEN_DIR=/data/golden tools/run_golden.sh
```

It compares every match of every type in Fast mode, without and with the strict rule switches, in Full mode when the
directory records it, and the redaction of the chat requests, with the recorded outputs, and fails on any
difference, counted by type and class. Without `OPENANONYMIZER_GOLDEN_DIR` it checks the synthetic fixture.
[docs/golden.md](docs/golden.md) explains the format, the update after a deliberate change and the current numbers;
`openanonymizer dump` writes the engine's spans for a corpus when you need to look at one difference (corpus text:
keep it outside the repository).

### Benchmarks

```sh
cargo build --release
./target/release/openanonymizer bench --corpus /path/to/corpus.jsonl
cargo build --release -p openanonymizer-cli --features rx-stats   # per-pattern timings for `profile`
OPENANONYMIZER_RX_STATS=1 ./target/release/openanonymizer profile --corpus /path/to/corpus.jsonl 2000
```

`cargo build --profile profiling` keeps debug info for profilers.

## Rule files

The engine's patterns and word lists live in `crates/openanonymizer-core/rules/*.toml`, in Rust regex syntax with
their lookaround checks as explicit fields (docs/design.md, Rules section). They are edited by hand. `cargo test`
compiles every rule and checks the golden fixture; run the golden gate on the corpus as well before changing a
pattern or a word list.

## Generated files

Data is generated from its upstream source, never retyped. Regenerate after the corresponding change and commit the
result together with it. None of the generators needs Python; the table generators download their pinned
upstream files and check each one's SHA-256:

| File | Generator | When |
|---|---|---|
| `crates/openanonymizer-core/src/text/char_tables.rs` | `cargo xtask gen-unicode` | a Unicode version change |
| `crates/openanonymizer-stdnum/src/tables.rs` | `cargo xtask gen-stdnum-tables` | a python-stdnum upgrade (change the release and the hashes in `xtask/src/gen_stdnum.rs`) |
| `crates/openanonymizer-core/src/detectors/phone/plan/data.rs` | `tools/gen_phone_metadata.sh` (no Python: downloads libphonenumber's metadata of the pinned release) | a libphonenumber upgrade (change the release and its SHA-256 in the script) |
| `bindings/c/openanonymizer.h` | `cbindgen --config bindings/c/cbindgen.toml --crate openanonymizer-c --output bindings/c/openanonymizer.h` | a change to `bindings/c/src/lib.rs` |
| `bindings/smoke/expected.jsonl` | `./target/release/openanonymizer json bindings/smoke/texts.json > bindings/smoke/expected.jsonl` | a deliberate engine change (review the diff) |

The licence files at the root (`LICENSE`, `THIRD_PARTY_NOTICES`, `COPYING.LESSER`) are the authoritative ones.
Every crate and the Python binding keep real copies of the ones they ship, because a package can only include files
from its own directory; after changing a root file, copy it over the package copies (`cargo test` checks that they
match).

All generators run from the repository root and are deterministic. The verdict fixtures of python-stdnum and
phonenumbers (`crates/openanonymizer-stdnum/tests/fixtures/stdnum.jsonl.gz`,
`crates/openanonymizer-core/tests/fixtures/phone_plan.jsonl.gz`) are frozen: they were recorded once from those
Python libraries, and the README next to each says from which release and how. New smoke and golden texts must be
self-written synthetic examples; record their expected outputs with `openanonymizer golden-update` and review them.

## Commits and pull requests

[Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```text
<type>(<optional scope>): <imperative, lower-case summary, at most 72 characters>

<optional body: why, when it is not obvious>
```

Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`, `style`, plus `deps` and
`revert`. Scopes: `api` (the `openanonymizer` facade crate), `core`, `stdnum`, `cli`, `python`, `node`, `wasm`, `c`,
`go`, `bindings`, `golden`, `tools`, `xtask`, `release`, and for documentation that belongs to none of them
`changelog`, `license`, `github` (files under `.github/` other than workflows), `design` and `contributing`. One
binding per commit; workspace and build changes go in their own `build:` commit. Wrap commit bodies at 72 columns.
Mark breaking changes with `!` (`feat(core)!: ...`) and a `BREAKING CHANGE:` footer.

Keep commits small and logical, each building on its own. Never commit build artefacts (`target/`, wheels,
`.node`, `.wasm`, `.dylib`), virtual environments, `node_modules`, generated reports or any evaluation data.

Pull requests are squash-merged, and the PR title becomes the commit on `main`: CI checks that it is a
Conventional Commit. release-please writes [CHANGELOG.md](CHANGELOG.md) and picks the next version from those
titles (`feat` a minor release, `fix`, `perf`, `deps` and `revert` a patch release; the other types none), so
say in the title what a user will notice, and do not edit the changelog by hand.

Releases: [docs/releasing.md](docs/releasing.md).

## Repository layout

```text
crates/
  openanonymizer/                public Rust API (a facade over the core)
  openanonymizer-core/           the engine
    rules/*.toml                 every pattern and word list, one file per detector or cue family
    src/engine/                  Redactor and its builder, the analysis pipeline, overlap resolution, placeholders,
                                 chat requests, the scan limits
    src/text/                    text with code-point offsets, folding, character classes, the spoken and noise views
    src/cues/                    context cues: per-language cue words, their dispatch tables and lookups
    src/matching/                compiled rules (regex, lookaround checks in code, backtracking fallback), word lists,
                                 literal-prefix gates, per-thread search state
    src/detectors/               the Detector trait and one module per detector: email, phone/, payment/ (card,
                                 iban, expiry), identity/ (typed, registry/, contextual/, labelled, partial/,
                                 id_labels), company, address/, birth_date/, network/, device/, document/,
                                 contact/, secrets/
    src/observe.rs               per-call stats and tracing spans
  openanonymizer-stdnum/         checksum validators: checksum/ (luhn, mod11, mod97, verhoeff, ean), one module per
                                 country with one file per scheme (es/dni.rs, fr/nir.rs, ...), the Scheme enum
    tests/fixtures/golden/       the golden fixture: synthetic texts and their expected outputs
  openanonymizer-model/          the model of Full mode (ONNX Runtime, loaded at run time),
                                 its download and cache (src/published.rs: the repository, revision and file hashes)
  openanonymizer-cli/            the `openanonymizer` binary: redact, benchmarks, the golden gate
bindings/                        python, node, wasm, c, go, and the cross-binding smoke test (smoke/)
tools/                           the golden gate script and the phone metadata generator
xtask/                           repository tasks: release checks and publishing, the Unicode and stdnum tables
fuzz/                            cargo-fuzz targets
docs/                            user and contributor docs (index: docs/README.md)
.cargo/                          cargo aliases and the clippy and cargo-deny configuration
.github/                         CI and release workflows, release-please configuration
```

A detector is a module under `src/detectors/`. The identifier detectors and the category finders implement
`Detector` (`find(text, cues, earlier findings)`) and run in the order of `IDENTIFIERS` and `FINDERS`
(`detectors/mod.rs`); the e-mail, address and partial-value finders are steps of the pipeline in
`engine/analyze.rs`. A detector's patterns and word lists live in its rule file (`rules/<name>.toml`, named after the
detector or cue family) and compile on first use; code refers to a rule as `rule!("<file>.<key>")`.
[docs/design.md](docs/design.md) describes every module and the rule format.
