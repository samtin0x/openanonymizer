# OpenAnonymizer design

This document describes how the engine is built: the workspace, the detection pipeline, the rule files, text
handling, concurrency and the WASM build. One Rust engine ships as a Rust crate, Python wheels, a WASM package, a
Node addon and a C ABI (used by Go). Its behaviour is pinned by golden outputs ([golden.md](golden.md)).

## Workspace layout

```
crates/
  openanonymizer/          public Rust API: re-exports Redactor, Match, Mapping, ... from the core
  openanonymizer-core/     the engine
    rules/*.toml           every pattern and word list, one file per detector or cue family
    src/engine/            Redactor, builder, pipeline, overlap resolution, mappings, chat requests, step limits
    src/text/              UTF-8 text with code-point offsets, folded text, character tables, digit views
    src/matching/          the rule format and how a rule is compiled and run
    src/cues/              cue words and labels, per-character dispatch tables, phone hints
    src/detectors/         one module or directory per detector family (detectors.md)
    src/judge/             Full mode: judge candidates and the name tagger (modes.md)
    src/surrogate/         surrogate values (surrogates.md)
    src/observe.rs         per-call stats, compile stats, tracing spans (observability.md)
    tests/                 golden fixture, smoke JSON, phone-plan fixture, property tests, documented limits
  openanonymizer-stdnum/   checksum and structure validators (no dependencies)
  openanonymizer-model/    the judge model: tokenizer, ONNX session, download and hash check
  openanonymizer-cli/      the `openanonymizer` binary: redact, golden gate, benchmarks, rule listings
bindings/
  python/  PyO3 + maturin, abi3 wheel; package `openanonymizer`
  wasm/    wasm-bindgen; npm `@openanonymizer/wasm`
  node/    napi-rs; npm `openanonymizer`
  c/       C ABI + cbindgen header `openanonymizer.h`; library `libopenanonymizer`
  go/      cgo package `openanonymizer`
  smoke/   synthetic texts, expected JSON and runners for every binding (run_all.sh)
tools/     run_golden.sh, gen_phone_metadata.sh, names/ (the given-name list)
xtask/     `cargo xtask`: release checks, publishing, Unicode and stdnum table generators
```

Dependencies point one way: `openanonymizer-stdnum` <- `openanonymizer-core` <- `openanonymizer`, the CLI and the
bindings. The bindings depend on the core directly so the C library can also be called `openanonymizer`. The
`parallel` feature (default) enables rayon; the WASM build turns it off.

## Pipeline

`Redactor::analyze` runs these steps (`engine/analyze.rs`). Each finder sees the matches found before it.

1. **Prepare**: map other-script digits to ASCII (same length) and build the `Text` offset maps.
2. **E-mails**, then **cues**: the folded text and the cue words, labels and field keys every later finder reads.
3. **Addresses**, then the **identifier finders** (`IDENTIFIERS` in `detectors/mod.rs`): typed recognisers and the
   national registry, cue-bound values, phones, IBANs, company IDs, cards and labelled values. Then the
   **partial values** (masked runs, last-N phrases).
4. **Views**: the identifier finders run again on the spoken-digits view (when `spoken` is on) and on the
   noise-normalised view.
5. **Category finders** (`FINDERS`): dates of birth, IP addresses, devices, documents, secrets, contacts, people,
   organisations, quasi-identifiers and special categories.
6. **Resolve** overlaps, then retype values by the scheme a label names, add document labels and card expiry dates.
7. **Full mode only**: the judge scores the shapes the rules left uncovered, and the name tagger finds names and
   organisations in running text. Their matches join the rule matches through the same resolution
   ([modes.md](modes.md)).

## Rules

Every pattern is a rule in `crates/openanonymizer-core/rules/`, one TOML file per detector or cue family. A file
holds `[rule.<key>]` patterns, a `[words]` table of word lists, `[alternation]` entries, `[lexicon.<key>]` word
lists and structured sections (registry `[[layout]]`, secret `[[provider]]`, plate `[[plate]]`, dispatch tables,
per-language cue patterns). The files are embedded with `include_str!` and parsed on first use (`rules.rs`). Code
refers to a rule as `file.key` (`rule!("views.run")`); plain regexes in code use `rx!`.

A rule (`matching/spec.rs`) is a Rust regex plus explicit fields for what that regex engine cannot do:

| field | meaning |
|---|---|
| `regex` | the pattern, Rust syntax, no lookarounds |
| `ignore_case` | case-insensitive matching |
| `before` | lookbehinds on the match start |
| `at_start` | lookaheads at a fixed offset from the start |
| `followed_by` | what must follow the match; consumed, but the reported match ends where `regex` ends |
| `after` | lookaheads on the match end, with `backtrack` as the fallback when one fails |
| `backtrack` | the whole pattern for fancy-regex (lookarounds, backreferences) |
| `prefilter` | a lookaround-free superset of `backtrack`; the backtracking engine only runs at its starts |
| `scan_starts` | match anchored at each start in a class, gated by the rule's literal prefixes |
| `never` | the pattern never matches |
| `any_of` | an ordered alternation of rules, each with its own checks |

A rule runs on the cheapest engine that gives an exact result (`matching/rx/`): **in code** (one repeated class
or a fixed sequence of one-character classes), **regex** (the regex-automata meta engine, leftmost-first, with
`before` and `at_start` checked in code), **regex+checks** (`after` checked in code, fancy-regex anchored at that
start when it fails) or **backtrack** (fancy-regex alone, at the starts where `prefilter` matches). Most
lookarounds are lowered into the fields above; 91 rules stay on the backtracking engine because they use
backreferences or lookarounds whose position depends on the path taken. `openanonymizer patterns` lists every
rule's engine. Large word lists are matched anchored where one of their literal prefixes starts (one Aho-Corasick
scan), not by an unanchored search.

The rules share one character model, written out in each pattern: `[\p{L}\p{N}_]` for a word character,
`[\s\x1c-\x1f]` for white space, `\d` for any Unicode decimal digit, and `[iIİı]` where a case-insensitive pattern
has an `i`.

## Checksums (`openanonymizer-stdnum`)

A crate with no dependencies (WASM-safe), partly derived from python-stdnum 2.2 (used under BUSL-1.1 with its
author's permission, see THIRD_PARTY_NOTICES). `Scheme::is_valid(s)` and `is_valid_on(s, today)` give python-stdnum's verdict for any input,
including its compaction of separators, case and prefixes. It has 122 schemes plus validators python-stdnum lacks
(`custom.rs`). Date-dependent schemes take `today`; the engine passes its date (system clock in UTC, the JS clock
in WASM, or a date fixed on the builder). Where python-stdnum would raise an error, the validators return false.

`cargo test -p openanonymizer-stdnum` checks recorded verdicts on generated valid, invalid and mutated values
(`tests/fixtures/README.md`): 120,556 checks, 0 differences.

## Phone numbers

`detectors/phone/plan/` is our own phone-number parser and validator: `parse(raw, region)`, `is_valid_number`,
`is_possible_number`, `number_type` and the national prefix of a region. It is driven by public numbering-plan
metadata: 254 plans (245 regions, 9 non-geographical entities).

- **Data**: `plan/data.rs` is generated by `tools/gen_phone_metadata.sh` from the pinned numbering-plan metadata
  release (`PhoneNumberMetadata.xml` of libphonenumber 9.0.43, checked by SHA-256). It keeps calling codes,
  prefixes, leading digits, and the patterns and possible lengths of each number type; formatting rules are left
  out.
- **Parser**: accepts only what a phone candidate can hold (decimal digits, a leading `+`, spaces, `-`, `.`, `/`,
  parentheses and a few dash-like characters) and returns `Unsupported` for anything else, such as extensions or
  letters. The finders in `detectors/phone/` cache its verdicts per thread (8,192 entries).
- **Test**: `tests/phone_plan.rs` replays recorded verdicts (parse result, calling code, validity, possibility,
  type) on 223,816 synthetic numbers in a frozen fixture: 0 differences.

Numbering plans change with every release, so the pin has to move from time to time. To upgrade, change the pin,
rerun the script, then run the phone fixture test (it shows which verdicts change) and the golden gate.

## Text handling

- Input is UTF-8 `&str`. Detectors work on code-point offsets (`Text`: the chars and the byte <-> code-point
  maps); regex results are converted once at the `matching` boundary.
- Output offsets are code points. The JSON also carries UTF-8 byte offsets (`byte_start`, `byte_end`) for Go and C.
  JS strings index UTF-16, so JS callers convert or use the redacted text.
- The digit view and the folded text (`text/fold.rs`: lower case without accents) keep the length of the source,
  so every offset maps back. A character whose lower case is longer stays as it is. The fold table is `fold_pairs`
  in `rules/cues.toml`.
- Character classes (`text::chars`) use generated Unicode 15.0 tables (`cargo xtask gen-unicode`), not Rust's
  `char` methods, so results do not move with the Rust toolchain's Unicode version.

## Names, organisations, quasi-identifiers and special categories

These rule finders run after the other category finders and share one analysis per text: labelled fields
(`label: value`, `key=value`, XML tags, SQL `INSERT` columns, table cells under a header), matched against
per-language label lists on the folded text. Names (on by default) come from name and role fields, letters,
chat speakers and e-mail authors, and in running text from a given name of the built-in list or a title before a
surname (`person/prose/`, `rules/names.toml`). Vetoes keep out places, brands, characters, organisations and given
names that are also common words. Names found are masked again wherever they recur, in the text and across a chat
request. Organisations are always on. Quasi-identifiers and special categories are opt-in and only take values of
their labelled fields in a text that names a person. The full list of types is in [detectors.md](detectors.md).

## Concurrency

- `Redactor` is an immutable value, `Send + Sync` (tested), and can be shared freely.
- There is no global mutable state except the regex compile counters of `observe`. Every pattern and table is a
  `LazyLock` or a per-key `OnceLock`. Each compiled regex keeps its scratch space per thread, or in a pool for
  large automata. Per-text caches are owned by the call.
- `analyze_batch` and `redact_batch_json` use rayon (feature `parallel`). The Python binding releases the GIL, the
  Go binding is safe from many goroutines with one handle, and the Node binding has a batch call.

## WASM

- Target `wasm32-unknown-unknown`: no threads, no clock (the date comes from `js_sys::Date`), panics abort. Only
  `fast` mode runs; `full` needs the judge model, which only native builds load.
- Size: 4.03 MB raw / 1.50 MB gzip (`gzip -9`), built with `opt-level=3` and wasm-opt `-Oz`. The budget is
  <= 4.5 MB raw / 1.5 MB gzip, checked by `cargo xtask wasm-size` in CI and before a release. The build is served
  compressed, so the gzip size is the one that counts. To stay small, the crates that run only at start-up (the
  TOML and regex parsers) are built with `opt-level = "s"`, the regex crates include only the Unicode tables the
  rules use, and the embedded rule files drop their comment lines and indentation (`build.rs`).
- Start-up: patterns compile on first use. `warmUp()` compiles the cue tables and the main paths ahead of time.
  Native warm-up takes 0.23 s on 12 cores (about 2 s of CPU time); WASM does it on one thread. See
  [performance.md](performance.md).

## Golden outputs

Every match in `fast` mode (with and without the strict switches), `full` mode's candidates and probabilities, and
chat-request redactions are pinned on a committed fixture of synthetic texts (`tests/golden.rs`) and on a private
corpus (`tools/run_golden.sh`). A deliberate change updates them (`openanonymizer golden-update`) in the same
commit. See [golden.md](golden.md).

## Behaviour worth knowing

- **Chat requests** (`redact_messages`) scan string `content` and the `"text"` string of each object in a
  `content` array. Every other field (tool-call arguments, nested tool results, `name`) passes through unscanned.
  A gateway that forwards such fields must redact them itself ([security.md](security.md)). Numbers keep their
  digits as written.
- **Strict switches** (`--strict`, `strict(true)`) are an option of either mode, not a mode.
- **Scheme labels**: several schemes accept the same digits (a 9-digit Luhn number is both a Canadian SIN and an
  Israeli ID). After resolution, a label that names a scheme ("PESEL", "NIF") types the value it binds: the first
  of its schemes whose check passes (`checksum`), else the first whose shape fits (`context`), else a generic type.
  Spans never change.
- **`today`** is UTC unless fixed on the builder, read on every call.

## Limits

- **Start-up**: about 2 s of CPU time to compile every pattern (0.23 s of native warm-up on 12 cores).
- **Backtracking**: fancy-regex runs with a 10M-step limit per run. A run that reaches it marks the scan
  incomplete; the redactor's `LimitPolicy` then masks the whole text (default), refuses or reports
  ([security.md](security.md)). No golden corpus text reaches the limit.
- **Input size**: a call refuses more than `max_input_bytes` (10 MiB by default). Time is linear in the input, but
  the slowest shape measured (single digits and spaces) costs about 5 s per MiB.
- **Memory**: one thread peaks at about 0.76 GB, half of it compiled automata; each further thread adds about 70
  to 90 MB ([performance.md](performance.md)).
- **Batch scaling**: 1 -> 4 threads gives 3.1x; the rest is lost to cache and memory pressure.

## Reproduce (from the repository root)

```sh
cargo build --release && cargo test --workspace            # Rust crates; golden, stdnum and phone fixtures; smoke
OPENANONYMIZER_GOLDEN_DIR=DIR tools/run_golden.sh            # the golden gate on the private corpus
bindings/smoke/run_all.sh                                    # Python / WASM / Node / Go, byte-identical JSON
./target/release/openanonymizer bench --corpus FILE          # Rust latency + batch throughput
./target/release/openanonymizer loop 3 8 --corpus FILE       # steady-state throughput (performance.md)
./target/release/openanonymizer stats --corpus FILE          # time per stage, compile time (observability.md)
./target/release/openanonymizer patterns                     # engine per rule (regex / regex+checks / backtrack)
```
