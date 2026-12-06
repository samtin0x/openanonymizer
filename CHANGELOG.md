# Changelog

All notable changes to this project are documented in this file.

Each release's section is written by release-please from the Conventional Commits merged since the previous
release (docs/releasing.md). This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Until 1.0.0, a minor version may change detection results; every such change is listed here.

## [0.2.0](https://github.com/samtin0x/openanonymizer/compare/v0.1.0...v0.2.0) (2026-12-06)


### Features

* **licence:** license OpenAnonymizer under BUSL-1.1 only ([#33](https://github.com/samtin0x/openanonymizer/issues/33)) ([cde9bf6](https://github.com/samtin0x/openanonymizer/commit/cde9bf6b41c0d8f43f7f32b8bdfde4224a036ba3))

## 0.1.0 (2026-12-05)


### Features

* initial public release ([9b54b73](https://github.com/samtin0x/openanonymizer/commit/9b54b73559f02ee49351bafcd9220044af510384))


### Bug Fixes

* **release:** package only the C libraries a target builds, build aarch64 manylinux wheels on 2_28 ([5f2a454](https://github.com/samtin0x/openanonymizer/commit/5f2a45434a8c1c5dcb6610ca2952fdd16a207b15))
* **release:** strip embedded LLVM bitcode from the Go module's static libraries ([5b3af4e](https://github.com/samtin0x/openanonymizer/commit/5b3af4e280496d1a3a5bb93cd2de3d9643df029b))

## [Initial development]

Written by hand before release automation: what the first release (0.1.0) contains.

### Added

- Licensed under the Business Source License 1.1 (`BUSL-1.1`): free production use below USD 5,000,000 in
  revenue and in external funding, each version converting to Apache-2.0 four years after its first public
  release. Third-party notices in `THIRD_PARTY_NOTICES` (python-stdnum, LGPL-2.1-or-later; the Rust dependencies;
  ONNX Runtime, loaded at run time; the Wikidata given names, CC0 1.0).
- The Rust engine (`openanonymizer-core`, re-exported by the `openanonymizer` facade crate): rule files of patterns
  and word lists compiled on first use, normalised views of the input, context cues in the supported languages,
  overlap resolution and numbered or keyed placeholders. Detectors:
  - e-mail addresses, payment cards and their expiry dates, IBANs, credentials, and API keys (138 provider
    rules);
  - national identifiers: typed and labelled values, the national ID registry of bare and separated layouts, and
    the cue-bound values of the contextual finders, checked by 122 schemes derived from python-stdnum 2.2 and
    custom validators (`openanonymizer-stdnum`, pure Rust);
  - company VAT, register and tax numbers (49 schemes, `COMPANY_ID_UNVERIFIED` for a labelled value that none
    accepts);
  - phone numbers on libphonenumber's numbering plans (release 9.0.43), compiled into the engine;
  - postal addresses, including Chinese, Japanese, Korean and Thai addresses and address records in JSON and
    tables;
  - partly disclosed values (`<KIND>_PARTIAL`), document labels (`PASSPORT`, `NATIONAL_ID`, `DRIVER_LICENSE`);
  - dates of birth, IP addresses, IMEIs, MAC addresses, coordinates, licence plates, profile URLs and usernames;
  - people's names from rules (`PERSON`, on by default): name and role fields, letters, chat speakers, e-mail
    display names, and running text (a given name of a built-in list of about 3,000, from Wikidata, before a
    surname or in a person context; a title before a surname), each name's given and family names then masked
    wherever they occur again, in the text and across the messages of a chat request, with the name parts of
    e-mail local parts and usernames;
  - names of companies and organisations (`ORGANIZATION`, always on): a name before a legal form, and the
    organisation a corporate e-mail domain names;
  - opt-in quasi-identifiers (`QUASI_*`) and special categories (`SPECIAL_*`) of labelled fields in a text about a
    person.
- Modes (`docs/modes.md`): Fast (the rules) and Full (the rules and a judge model that scores the shapes the
  rules left uncovered, at 0.70; `openanonymizer-model`, ONNX Runtime loaded at run time), and the strict rule
  switches as an option of either mode.
- The judge model's name tagger in Full mode (schema 2 models, `config.json` `tagger` block): people's names and
  organisations in running text, with a person's given and family names as `parts` in the JSON result, at the
  thresholds of the model's `tagger.thresholds.strict` (engine fallback 0.80 and 0.85). It runs by default
  whenever the model has one (`names_model` `auto`; a schema 1 model runs the judge alone); `off` turns it off and
  `always` requires it (C: `OPENANONYMIZER_NAMES_MODEL_AUTO` is 0, `_OFF` 1, `_ALWAYS` 2; Go: `NamesModelAuto` is
  the zero value). The run manifest records the setting as `"names_model"` (`"off"` in Fast mode and in
  WebAssembly, which never run the tagger). Checked with `golden-check` and `ner-parity`. A network that takes a
  `task` input (an `If` on it picks the judge's or the tagger's layers) runs only the path each call needs, with
  the same scores.
- Rust API: `Redactor::new` / `builder` / `to_builder`, `redact`, `redact_with` (a `Mapping` kept across texts),
  `analyze`, `analyze_batch`, `redact_text_json`, `redact_batch_json`, `redact_messages` /
  `redact_messages_json` (chat requests: one mapping per request, values split across two user messages as
  `<TYPE>` + `<TYPE>_CONT`), `warm_up` / `try_warm_up`, `analyze_with_stats` and `observe::compile_stats`
  (`docs/observability.md`), an optional `tracing` span per stage, and the `Error` type.
- Safety limits (`docs/security.md`): `max_input_bytes` (10 MiB by default); a rule that reaches the backtracking
  engine's step limit marks the result incomplete, and `on_limit` chooses between masking the whole text as
  `<UNSCANNED_1>` (default), refusing and reporting what was found; a validated "today", fixed or read from a
  clock on every call.
- Keyed placeholders: `<TYPE_hex>` from the HMAC-SHA256 of the type and value under a key, stable across runs.
- Bindings, all returning byte-identical JSON: Python (`openanonymizer`, abi3 wheels), Node.js (`openanonymizer`,
  napi-rs), WebAssembly (`@openanonymizer/wasm`), C ABI (`openanonymizer.h`) and Go
  (`github.com/samtin0x/openanonymizer/bindings/go`). A panic inside the engine fails the call instead of
  aborting the host process. Each turns the opt-in finders on with its own option (`quasi`, `special`; in
  C, `openanonymizer_redactor_with_categories`).
- The `openanonymizer` command-line tool: `redact`, `messages` and `json` (`--quasi`, `--special` for the
  opt-in finders), and developer commands for the golden gate, dumps, benchmarks and rule listings.
- Golden outputs that pin the engine's behaviour on a committed synthetic fixture and on a development corpus
  (`docs/golden.md`); a smoke test for every binding.
- CI (format, lints, tests, MSRV, cargo-deny, every binding's smoke test) and a release pipeline: release-please
  versioning, a dry-run path and approval-gated publishing to crates.io, PyPI, npm, GitHub Releases and Go module
  tags.
