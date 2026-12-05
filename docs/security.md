# Limits and failure modes

This page lists the limits on a call, what happens when one is reached, and what you need to do about it. To report
a security problem, see `SECURITY.md`.

## The input size limit

Every call checks its input size in UTF-8 bytes before doing any work. The default is 10 MiB
(`DEFAULT_MAX_INPUT_BYTES`); a larger input fails at once. A chat request counts as a whole (the JSON text for
`redact_messages_json`, the sum of the texts for `redact_messages`). Batch calls check each text on its own, with no
limit on the total.

| surface | option | error |
|---|---|---|
| Rust | `RedactorBuilder::max_input_bytes(n)` | `Error::InputTooLarge { len, limit }` |
| Python | `Redactor(max_input_bytes=n)` | `InputTooLargeError` (a `ValueError`) |
| Node.js | `new Redactor({ maxInputBytes: n })` | `Error` with `code === "ERR_INPUT_TOO_LARGE"` |
| WASM | `r.setMaxInputBytes(n)` | `Error` with `name === "InputTooLargeError"` |
| C | `OpenAnonymizerOptions.max_input_bytes` | `OPENANONYMIZER_ERR_INPUT_TOO_LARGE` (5) |
| Go | `Options{MaxInputBytes: n}` | `ErrInputTooLarge` |
| CLI | `--max-input-bytes N` | exit status 3, nothing written; reads at most N + 1 bytes |

`usize::MAX` (`SIZE_MAX` in C) turns the check off. Keep a limit: a call holds several copies of its input (4 to 28
bytes per character each), and its time grows with the input.

## Time per call

Time grows linearly with the input. Most shapes measured take 0.5 to 1.2 s for 1 MiB (CLI start-up included). The
slowest shapes measured (single digits
separated by spaces, short tokens like `AB12`, repeated on one line) take 4 to 5 s per MiB, so a call at the default
limit can take close to a minute (50.4 s measured for 10 MiB of digits). A very long line holding many address
labels, YAML list items or document-number labels can still cost more than linear time.

No binding has a deadline or a way to cancel a call. If you must answer quickly, lower `max_input_bytes` (at 1 MiB
every measured shape stays near 5 s) or put a timeout around the call.

## Incomplete scans and `<UNSCANNED_1>`

About a hundred rules run on a backtracking regex engine, and each run stops after 10 million steps. A stopped run
has no answer: the text may hold a match it did not reach. The engine never treats this as "no match". It marks the
scan incomplete and applies the limit policy:

| policy | the call returns | use it to |
|---|---|---|
| `Mask` (default) | the whole text replaced by `<UNSCANNED_1>`, with `complete` false | fail closed and keep serving |
| `Refuse` | an error | fail closed and let the caller decide |
| `Report` | the matches found, with `complete` false | fail open; you must check the flag |

The mask covers the whole text because a missed cue can affect a finding far away (a birth-date cue reaches 300
characters back). In a chat request each text is judged on its own.

| surface | flag | policy option | refused |
|---|---|---|---|
| Rust | `Analysis::complete`, `Redaction::complete`, `ChatRedaction::complete` | `on_limit(LimitPolicy::…)` | `Error::Incomplete` |
| JSON (every binding) | `"complete": false` | | |
| Python | `Redactor.redact(text).complete`, the JSON | `limit_policy="mask" / "refuse" / "report"` | `IncompleteScanError` (a `ValueError`); also raised under `"report"` by `redact_text` and `analyze`, which have no flag |
| Node.js | the JSON | `limitPolicy` | `code === "ERR_INCOMPLETE_SCAN"` |
| WASM | the JSON | `setLimitPolicy(name)` | `name === "IncompleteScanError"` |
| C | the JSON | `limit_policy` (`OPENANONYMIZER_LIMIT_MASK / _REFUSE / _REPORT`) | `OPENANONYMIZER_ERR_INCOMPLETE` (6) |
| Go | the JSON | `Options.LimitPolicy` | `ErrIncomplete` |
| CLI | exit status 4 (output follows `--on-limit`; nothing is written under `refuse`) | `--on-limit mask / refuse / report` | exit status 4 |

None of the 34,229 texts of the [golden corpus](golden.md) reaches the limit; it is a safety net.

## Chat requests

The chat calls (`redact_messages_json` and each binding's equivalent) scan only a message's string `content` and the
`"text"` string of each part in a `content` array. Everything else is copied through unscanned, including
`tool_calls[].function.arguments`, nested tool results and `name`. `"texts"` in the result counts the strings
scanned. A gateway that forwards tool calls or tool results must redact those fields itself (for example with
`redact_text_json`) or drop them.

## Keyed placeholders

By default placeholders are numbered per call (`<EMAIL_1>`), so the same value gets unrelated placeholders in
separate calls. With a placeholder key, each placeholder is `<TYPE_hex>`: the first 12 hex digits (8 to 16,
configurable) of HMAC-SHA256(key, type + `"\x1f"` + value). The same value under the same key then gets the same
placeholder in every call, file and process. That changes what the output is:

- **It is pseudonymised personal data, not anonymous data.** One person's placeholders link every record that
  mentions them, and each redaction returns the mapping that reverses them.
- **Anyone with the key can re-identify values by hashing guesses.** A national ID, one country's phone numbers, a
  date of birth or a card number of a known issuer can be searched in full in seconds to minutes on a laptop. Keep
  the key with your secrets, never with the output.
- **Use one key per purpose.** Outputs under the same key can be joined. Rotating the key is the only way to break
  the link between old and new output.
- **Short tags collide at scale.** Within one mapping (one call, or one shared `Mapping`) a collision is detected and
  the later value gets a longer tag, which is then not stable across calls. Across calls a collision is not
  detected, and two people share a placeholder. Odds that any two of n distinct values of one type collide:

  | distinct values of one type | 8 hex digits | 12 hex digits (default) | 16 hex digits |
  |---|---|---|---|
  | 10,000 | 1.2% | 0.000018% | ~0 |
  | 100,000 | 69% | 0.0018% | ~0 |
  | 1,000,000 | ~100% | 0.18% | 0.0000027% |
  | 10,000,000 | ~100% | 16% | 0.00027% |

- **The key is not kept or printed.** The engine keeps only the HMAC state (`Debug` shows `PlaceholderKey(..)`).
  The CLI reads the key file as raw bytes, so a trailing newline is part of the key.

| surface | key | length |
|---|---|---|
| Rust | `RedactorBuilder::placeholder_key(bytes)` | `RedactorBuilder::placeholder_length(n)` |
| Python | `Redactor(placeholder_key=b"...")` (or a `str`, as UTF-8) | `Redactor(placeholder_length=n)` |
| Node.js | `new Redactor({ placeholderKey })` (string or `Uint8Array`) | `placeholderLength` |
| WASM | `r.setPlaceholderKey(key)` (string or `Uint8Array`; `null` to clear) | `r.setPlaceholderLength(n)` |
| C | `openanonymizer_redactor_with_placeholder_key(r, key, key_len, length)` | its `length` (0: 12) |
| Go | `Options{PlaceholderKey: key}` | `Options{PlaceholderLength: n}` |
| CLI | `--placeholder-key-file PATH` | `--placeholder-length N` |

An empty key, or a length outside 8 to 16, is refused.

## Surrogates

[Surrogates](surrogates.md) replace values with fakes of the same type, country and layout. Everything said above
about keyed placeholders applies to them too. In addition:

- **The output is pseudonymised personal data.** The key recomputes each surrogate and the mapping reverses it. Under
  the GDPR these are the "additional information" to keep separately (Art. 4(5)). Destroying both ends that link,
  but the rest of the text and any missed values can still make it personal data (Recital 26). Surrogates alone do
  not make a release "anonymous", "certified" or "ISO/IEC 27559 compliant". Under HIPAA, do not present keyed
  surrogates as a Safe Harbor re-identification code without legal advice.
- **`invalid` values are invalid by design, not by guarantee.** A phone number of no known plan, or of a country the
  plan data covers only in part, gets random digits that may be in service. A `CN_RIC` or `MX_CURP` whose valid form
  is not found within the attempt budget gets random characters in its layout.
- **Some attributes of the original are kept**, such as a phone's calling code or a card's brand. See
  [the per-type table](surrogates.md#per-type); the run manifest lists them per type.

Do not:

- **Release the mapping or the key with the text.** The release output and the manifest hold no original value.
  `--mapping-out` writes a file readable by its owner only, and the CLI prints original values next to surrogates
  only with `--with-originals`.
- **Use `valid` for data that leaves your control.** A valid ID, card or phone number may belong to a real person.
- **Rely on surrogates to hide what the detector missed.** Realistic fakes make missed values harder to spot (in an
  81-note pilot about 90% of residual identifiers were concealed; Carrell et al., JAMIA 2013, and a 2019 machine
  attack weakened that effect). That is a side effect, not a guarantee.
- **Link releases you want kept apart.** Scope the key per release and recipient (`key_scope`, `--release-id`,
  `--recipient`).
- **Use a short or guessable key.** The manifest's key fingerprint lets anyone test guessed keys offline. Use 32
  random bytes; surrogates refuse a key under 16 bytes.

The released text does not mark which values are surrogates. Ship the values-free manifest with it.

## "Today"

Some checks depend on the date (a birth date must lie in the past). By default "today" is read from the system
clock (UTC) on every call. `RedactorBuilder::today` fixes it, for tests and reproducible runs; `today_from` reads it
from a function you supply. The WASM build reads the JavaScript clock until `setToday` fixes it (`useClock` goes
back). A Rust program compiled to `wasm32-unknown-unknown` on the system clock gets `Error::NoClock`, never a
made-up date.

## Memory

One thread peaks at about 0.76 GB on the golden corpus. Each extra thread adds about 70 to 90 MB (1.0 GB at 4
threads, 1.5 GB at 12, 2.3 GB at 32). Run the engine on a pool sized to your cores (for example `analyze_batch` on
one rayon pool), not on a thread per request.

## The model download

`full` mode needs the model; `fast` mode never downloads, reads or writes it. Unless you give a model directory
(`judge_model` or `OPENANONYMIZER_JUDGE_DIR`), building a `full` redactor loads the model from a local cache and
downloads it there the first time. See [modes.md](modes.md).

**What is downloaded.** Three files from
[openanonymizer/openanonymizer-model](https://huggingface.co/openanonymizer/openanonymizer-model) on Hugging Face
(weights under BUSL-1.1, like the engine), at the revision pinned in `crates/openanonymizer-model/src/published.rs`:
`model_int8.onnx` (336,033,946 bytes), `tokenizer.json` (17,098,339 bytes) and `config.json` (1,531 bytes). Nothing
else is fetched and nothing is uploaded: no text, no telemetry.

**How it is checked.** The size and SHA-256 of each file are compiled into the engine. A download is kept only if
both match; otherwise the build fails (`Error::ModelDownload`; Python `ModelDownloadError`, Node
`ERR_MODEL_DOWNLOAD`, Go `ErrModelDownload`, C `OPENANONYMIZER_ERR_MODEL_DOWNLOAD`, CLI exit status 6). Cached files
are checked again the first time a process uses them (about 0.2 s) and downloaded again if they do not match. A
mirror or proxy can withhold the model but not change it. TLS uses rustls with Mozilla's root certificates, and a
redirect from `https://` to plain HTTP is refused. Concurrent first downloads are serialised by a lock file.

**The cache.** `OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the platform cache directory (`$XDG_CACHE_HOME`
or `~/.cache` on Linux, `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows), under `judge/<revision>/`. A
directory given as `judge_model` or `OPENANONYMIZER_JUDGE_DIR` is not checked against the hashes: use it only for
your own model or a copy you trust.

**Network settings.** `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY` are honoured.
`OPENANONYMIZER_MODEL_BASE_URL` replaces `https://huggingface.co` with a mirror of the same
`<repo>/resolve/<revision>/<file>` layout; its files are checked the same way. No token is needed. If `HF_TOKEN` is
set, it is sent only to `https://huggingface.co`, never to another host.

**Offline use.** `OPENANONYMIZER_OFFLINE=1` (or `true`, `yes`, `on`) or `HF_HUB_OFFLINE=1` turns downloading off, and
a `full` redactor fails with `Error::JudgeModel` if the model is not cached. Download it beforehand with
`openanonymizer model download` (`download_model()` in Python, `downloadModel()` in Node, `DownloadModel` in Go,
`openanonymizer_download_model` in C). For a machine without network, copy the cache directory from another machine,
or point `OPENANONYMIZER_JUDGE_DIR` at the copied files.
