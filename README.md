<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
    <img alt="OpenAnonymizer" src="docs/assets/logo-light.svg" height="64">
  </picture>
</p>

<p align="center">
  Rules-first detection and redaction of personal data (PII) and secrets in text, with deterministic placeholders.<br>
  One Rust engine, with bindings for Python, Node.js, WebAssembly, C and Go.
</p>

<p align="center">
  <a href="https://github.com/samtin0x/openanonymizer/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/samtin0x/openanonymizer/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#license"><img alt="Licence: BUSL-1.1" src="https://img.shields.io/badge/licence-BUSL--1.1-c2410c"></a>
  <img alt="Rust 1.88+" src="https://img.shields.io/badge/rust-1.88%2B-2e2d2a">
  <img alt="Python 3.11+" src="https://img.shields.io/badge/python-3.11%2B-2e2d2a">
  <img alt="Node.js 22+" src="https://img.shields.io/badge/node-22%2B-2e2d2a">
  <img alt="Go 1.26+" src="https://img.shields.io/badge/go-1.26%2B-2e2d2a">
  <a href="https://huggingface.co/openanonymizer/openanonymizer-model"><img alt="Model on Hugging Face" src="https://img.shields.io/badge/%F0%9F%A4%97%20model-openanonymizer--model-2e2d2a"></a>
  <a href="https://huggingface.co/datasets/openanonymizer/piimark"><img alt="PIIMark on Hugging Face" src="https://img.shields.io/badge/%F0%9F%A4%97%20benchmark-PIIMark%20v1-2e2d2a"></a>
  <a href="https://openanonymizer.com"><img alt="openanonymizer.com" src="https://img.shields.io/badge/web-openanonymizer.com-c2410c"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/demo-dark.svg">
    <img alt="in: Bitte überweisen Sie die Kaution auf DE44 5001 0517 5407 3249 31 bis Freitag. out: Bitte überweisen Sie die Kaution auf &lt;IBAN_1&gt; bis Freitag. in: Name: Maria Lopez, DNI 48213067F, móvil +34 612 345 678. out: Name: &lt;PERSON_1&gt;, DNI &lt;ES_DNI_1&gt;, móvil &lt;PHONE_1&gt;" src="docs/assets/demo-light.svg">
  </picture>
</p>

## Highlights

- **Accurate where it matters.** On [PIIMark v1](https://huggingface.co/datasets/openanonymizer/piimark) (80,575 test items,
  34 languages), Fast mode finds **90.6%** of structured personal data and masks something in only **8.6%** of
  harmless texts. The 14 other open-source tools we ran find 30–78% and mask 27–92% ([Benchmarks](#benchmarks)).
- **Fast.** Under **0.1 ms** per text (p50) and over **40,000 texts/s** on 12 cores.
- **Rules, checksums and context first.** Values are found by layout, then confirmed by their check digits or by a
  nearby label ("DNI", "Steuer-ID", "numéro de sécu", ...) in 34 languages. The default mode loads no model: no
  network, no GPU, no download.
- **Deterministic placeholders.** The same value gets the same `<TYPE_n>` within a request, or the same keyed
  `<TYPE_hex>` across requests, so a model or a reviewer can still follow the text.
- **One engine everywhere.** Rust, Python, Node.js, WebAssembly, C and Go return the same JSON, byte for byte.
- **Pinned behaviour.** Every change is checked against golden outputs on 34,229 multilingual texts
  ([docs/golden.md](docs/golden.md)).

## Benchmarks

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/eval-dark.svg">
    <img alt="PIIMark v1: PII found against harmless texts masked. OpenAnonymizer Fast 90.6% / 8.6%, Full 91.8% / 13.0%; 14 other tools 30–78% / 27–92%." src="docs/assets/eval-light.svg">
  </picture>
</p>

[PIIMark v1](https://huggingface.co/datasets/openanonymizer/piimark), test split: 80,575 items in 34 languages, every
tool with its default settings. *Found*: structured personal data found (names, quasi-identifiers and special
categories excluded). *Masked*: harmless texts where the tool masked anything.

| Tool | Found | Masked |
|---|---|---|
| **OpenAnonymizer Fast** | **90.6%** | **8.6%** |
| **OpenAnonymizer Full** | **91.8%** | 13.0% |
| privaite | 77.8% | 67.2% |
| OpenAI Privacy Filter | 75.4% | 56.6% |
| GLiNER-PII (knowledgator) | 69.5% | 91.9% |
| Presidio | 65.5% | 89.8% |
| GLiNER2 | 59.4% | 69.4% |

All 16 tools, per category and per language: [openanonymizer.com/eval](https://openanonymizer.com/eval). The
benchmark, its scorer and the results are public:

<p align="center">
  <a href="https://huggingface.co/datasets/openanonymizer/piimark"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/card-piimark-dark.svg">
    <img alt="PIIMark v1 on Hugging Face: 114,081 items in 34 languages, scorer included." src="docs/assets/card-piimark-light.svg" width="420">
  </picture></a>
</p>

## Install

| Ecosystem | Command |
|---|---|
| Python (3.11+) | `pip install openanonymizer` (Full mode: `pip install 'openanonymizer[model]'`) |
| Node.js (22+) | `npm install openanonymizer` |
| Browser / edge (WebAssembly) | `npm install @openanonymizer/wasm` |
| Rust | `cargo add openanonymizer` |
| CLI | `cargo install openanonymizer-cli`, or a binary from GitHub Releases |
| Go (1.26+) | `go get github.com/samtin0x/openanonymizer/bindings/go` |
| C | `libopenanonymizer` + `openanonymizer.h` from GitHub Releases |

To build from source, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Modes

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/modes-dark.svg">
    <img alt="Fast and Full on the same texts. Fast masks the DNI and the name it can confirm by rules; Full also masks the names in running text." src="docs/assets/modes-light.svg">
  </picture>
</p>

| Mode | What runs | Use it for |
|---|---|---|
| `fast` (default) | rules only, no model | structured data with the fewest false positives; runs everywhere, WebAssembly included |
| `full` | rules + [openanonymizer-model](https://huggingface.co/openanonymizer/openanonymizer-model) | names in running text and ambiguous numbers, for a few milliseconds per text |

| Mode | Names found | Structured PII found | Harmless texts masked | Median time per text |
|---|---|---|---|---|
| `fast` | 49.5% | 90.6% | 8.6% | 0.10 ms |
| `full` | 84.4% | 91.8% | 13.0% | 5.8 ms |

PIIMark v1 test split; times on one server CPU core.

**The model.** Full mode runs one model, an XLM-RoBERTa encoder (int8, CPU only). It does two jobs: it checks the
candidates the rules could not confirm on their own (number, code and street shapes) and masks those it is confident
about, and it finds people's names and organisations in running text. On first use the engine downloads it from
Hugging Face (about 350 MB, once), checks the SHA-256 of every file and caches it. `OPENANONYMIZER_OFFLINE=1` turns
downloading off, and `openanonymizer model download` fetches it ahead of time
([docs/modes.md](docs/modes.md), [docs/security.md](docs/security.md#the-model-download)).

```python
r = Redactor(mode="full")  # pip install 'openanonymizer[model]'
```

<p align="center">
  <a href="https://huggingface.co/openanonymizer/openanonymizer-model"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/card-model-dark.svg">
    <img alt="openanonymizer-model on Hugging Face: the one model behind Full mode." src="docs/assets/card-model-light.svg" width="420">
  </picture></a>
</p>

## Quick start

```python
from openanonymizer import Redactor

r = Redactor()                       # thread-safe; releases the GIL
text, matches = r.redact_text("Write to ana.example@example.org")
print(text)                          # Write to <EMAIL_1>
```

```sh
echo "Mi DNI es 53817046J" | openanonymizer redact          # Mi DNI es <ES_DNI_1>
openanonymizer redact --json notes.txt                      # the JSON result
```

<details>
<summary><b>Rust</b></summary>

```rust
use openanonymizer::Redactor;

let r = Redactor::new(); // immutable, Send + Sync: build once, share
let out = r.redact("Write to ana.example@example.org")?;
assert_eq!(out.text, "Write to <EMAIL_1>"); // out.matches: code-point offsets, type, value, reason
let results = r.redact_batch_json(&["first text", "second text"]); // one Result per text, all cores
```
</details>

<details>
<summary><b>Node.js</b></summary>

```js
const { Redactor } = require("openanonymizer");

const r = new Redactor();
const { text, matches } = JSON.parse(r.redactTextJson("Write to ana.example@example.org"));
```
</details>

<details>
<summary><b>WebAssembly</b> (browsers, edge runtimes)</summary>

```js
import init, { Redactor } from "@openanonymizer/wasm";

await init(); // fetches the .wasm in a browser; resolves at once in Node.js
const r = new Redactor();
const { text } = JSON.parse(r.redactTextJson("Write to ana.example@example.org"));
```
</details>

<details>
<summary><b>Go</b></summary>

```go
import openanonymizer "github.com/samtin0x/openanonymizer/bindings/go"

r := openanonymizer.New() // safe for concurrent use
out, err := r.RedactJSON("Write to ana.example@example.org")
```
</details>

Every binding returns the same JSON: the redacted text, per match its code-point offsets (`str` indices in Python),
UTF-8 byte offsets, type, value, evidence (`reason`) and placeholder, and whether the whole text was scanned:

```json
{"text":"Write to <EMAIL_1>","matches":[{"start":9,"end":32,"byte_start":9,"byte_end":32,"type":"EMAIL",
 "value":"ana.example@example.org","reason":"pattern","placeholder":"<EMAIL_1>"}],"complete":true}
```

Inputs over 10 MiB (configurable) are refused with a typed error, and a scan that hits a rule's step limit never drops
a match silently: by default the whole text becomes `<UNSCANNED_1>` ([docs/security.md](docs/security.md)). Call
`warm_up()` / `warmUp()` at start-up to compile the rules before the first request (about 0.23 s).

## Features

<details>
<summary><b>Chat requests</b>: one mapping across messages, values split across messages</summary>

A whole request (a JSON array of `{"role", "content"}` messages) is redacted with one placeholder mapping, so a value
gets the same placeholder in every message, and a value split across two consecutive user messages is still found:

```sh
echo '[{"role":"user","content":"my DNI is 4821"},{"role":"user","content":"3067F"}]' | openanonymizer messages
# {"messages":[{"role":"user","content":"my DNI is <ES_DNI_1>"},{"role":"user","content":"<ES_DNI_CONT_1>"}],
#  "findings":[...],"placeholders":{"<ES_DNI_1>":{"type":"ES_DNI","value":"48213067F"},...},"complete":true}
```

Rust `redact_messages_json`, Python `redact_messages`, Node and WASM `redactMessagesJson`, Go `RedactMessagesJSON`,
C `openanonymizer_redact_messages_json`.
</details>

<details>
<summary><b>Keyed placeholders</b>: the same placeholder for a value in every call and file</summary>

With a key of your own, each placeholder is `<TYPE_hex>`, the first 12 (8 to 16) hex digits of
HMAC-SHA256(key, type + `"\x1f"` + value), so redacted records still join across calls, files and machines:

```python
r = Redactor(placeholder_key=b"replace with a long random secret")
r.redact_text("Mi DNI es 53817046J")[0]  # 'Mi DNI es <ES_DNI_ecdac08e393a>'
```

Keyed output is pseudonymised, not anonymous: anyone with the key can confirm a guessed value
([docs/security.md](docs/security.md#keyed-placeholders)).
</details>

<details>
<summary><b>Surrogates</b>: fake values of the same type, country and layout</summary>

`replace="surrogate"` writes a fake in place of each phone, IBAN, card, checksummed person ID, e-mail, profile URL,
IP, MAC, IMEI and secret, in the original's layout; a date of birth becomes its year and an age its band. `invalid`
(default) values are deliberately invalid; `valid` values are valid and may belong to a real person. Names,
addresses and special categories keep placeholders.

```python
key = load_key()  # 32 random bytes (secrets.token_bytes(32)), kept in a secret store
r = Redactor(replace="surrogate", placeholder_key=key)
release, mapping = r.redact_release("Llámame al +34 612 345 678")  # store the mapping apart
```

Still pseudonymised while the key or mapping exists ([docs/surrogates.md](docs/surrogates.md),
[docs/security.md](docs/security.md#surrogates)).
</details>

<details>
<summary><b>Names, quasi-identifiers and special categories</b></summary>

People's names (`PERSON`) are found by rules where a text's own conventions put a name: labelled name and role fields,
letter greetings and signatures, chat speakers, e-mail display names, and in running text a given name of a built-in
list before a surname or in a person context ("thanks Priya", "Lucía dijo"); a name found once is masked wherever its
words occur again, in the text and across the messages of a chat request. Names of companies and organisations
(`ORGANIZATION`, before a legal form or from a corporate e-mail domain) are always found: they are not personal data
themselves, but a firm's name can point to the person behind it. Quasi-identifiers (`QUASI_*`) and special categories (`SPECIAL_*`) are opt-in and taken from labelled
fields of a text that names a person:

```sh
printf 'Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension' | openanonymizer redact --quasi --special
# Patient: <PERSON_1>\nAge: <QUASI_AGE_1>\nDiagnosis: <SPECIAL_HEALTH_1>
```
</details>

## What it detects

| Family | Types |
|---|---|
| Contact | e-mail, phone (international and 36 national plans), postal address in any language, profile URL, username |
| Payment | card number and expiry, IBAN, partly disclosed values (`**** 4417`, "Visa ending in 4417") |
| National IDs | identity, tax and health numbers of about 60 countries (`ES_DNI`, `FR_NIR`, `DE_STEUER_ID`, `PL_PESEL`, `BR_CPF`, `KR_RRN`, ...), checked by their check digits, plus labelled IDs without one |
| Company IDs | VAT, register and tax numbers of 49 schemes |
| Documents and devices | passport, driving licence, licence plate, IMEI, MAC address, IP address about a person, coordinates |
| Secrets | API keys, tokens, private keys and credentials (138 provider rules) |
| People | names (on by default; fields, letters, chats, e-mail headers and running text), date of birth; organisations, quasi-identifiers and special categories (opt-in) |

Values are also found with separators, look-alike letters, zero-width characters, other scripts' digits or spelled
out in words. The full list is in [docs/detectors.md](docs/detectors.md).

## Documentation

The [docs/](docs/) folder renders on GitHub; [docs/README.md](docs/README.md) is the index.

- [Modes and the model](docs/modes.md)
- [Detectors](docs/detectors.md): every type and how it is found
- [Security](docs/security.md): limits, failure modes, keyed placeholders, the model download
- [Surrogates](docs/surrogates.md): fake values in place of placeholders
- [Design](docs/design.md), [performance](docs/performance.md), [golden outputs](docs/golden.md) and
  [observability](docs/observability.md)

## Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) covers building from source, the tests and
golden gates, the repository layout and the commit conventions; [CHANGELOG.md](CHANGELOG.md) lists every release.

## Security

Please report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

OpenAnonymizer is licensed under the [Business Source License 1.1](LICENSE) (SPDX `BUSL-1.1`):

- You may copy, modify and redistribute it, and use it in non-production settings, freely.
- Production use is free for organisations that (together with their affiliates) have both less than USD 5,000,000
  in total gross revenue in the preceding 12 months and less than USD 5,000,000 in total external funding (equity,
  debt or grants) since formation. Organisations above either threshold need a commercial licence from the
  Licensor.
- Four years after the first public release of each version, that version becomes available under the Apache
  License, Version 2.0.

The [LICENSE](LICENSE) file is the authoritative text. Third-party components keep their own licences; in particular
`openanonymizer-stdnum` is derived from python-stdnum, and those derived parts stay under the LGPL-2.1-or-later
([COPYING.LESSER](COPYING.LESSER)), so packages that contain the engine declare `BUSL-1.1 AND LGPL-2.1-or-later`.
See [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES).
