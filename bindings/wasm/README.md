# @openanonymizer/wasm

Rules-first redaction of personal data (PII) and secrets in text. The OpenAnonymizer engine as WebAssembly, for
browsers, edge runtimes and Node.js without a native addon.

```sh
npm install @openanonymizer/wasm
```

```js
import init, { Redactor } from "@openanonymizer/wasm";

await init();                        // fetches the .wasm in a browser; resolves at once in Node.js
const r = new Redactor();
const { text, matches } = JSON.parse(r.redactTextJson("Write to ana.example@example.org"));
// text === "Write to <EMAIL_1>"
```

Single-threaded, Fast mode only: the model runs in the native bindings.

| Setter | Default | Effect |
|---|---|---|
| `setMode(name)` | `"fast"` | `"fast"` is the only mode here; `"full"` throws |
| `setMaxInputBytes(n)` | 10 MiB | a larger input throws `InputTooLargeError` |
| `setLimitPolicy(name)` | `"mask"` | if a rule hits its step limit: `"mask"` (the text becomes `<UNSCANNED_1>`), `"refuse"` or `"report"` |
| `setPlaceholderKey(key)`, `setPlaceholderLength(n)` | none, `12` | keyed placeholders `<TYPE_hex>`, stable across calls; `null` turns them off |
| `setReplace(name)`, `setSurrogateProfile(name)` | `"placeholder"`, `"invalid"` | `"surrogate"`: fakes of the same type and layout. `"invalid"` fakes fail validation; `"valid"` ones pass and may be a real person's |
| `setNames(on)`, `setQuasi(on)`, `setSpecial(on)` | `true`, `false`, `false` | people's names; quasi-identifiers; special categories |

Methods: `redactTextJson`, `redactMessagesJson` (a chat request, one mapping), `redactRelease`, `manifest`, `warmUp`,
`setToday(y, m, d)`. Offsets are code points and UTF-8 bytes; JS strings index UTF-16 code units.

Errors are `Error`s named `InputTooLargeError`, `IncompleteScanError` or `NoRandomError`; a bad option or chat
request throws a plain `Error`. After a `WebAssembly.RuntimeError`, discard the module instance and load it again.

Docs: [modes and the model](https://github.com/samtin0x/openanonymizer/blob/main/docs/modes.md), [surrogates](https://github.com/samtin0x/openanonymizer/blob/main/docs/surrogates.md),
[security](https://github.com/samtin0x/openanonymizer/blob/main/docs/security.md), [all docs](https://github.com/samtin0x/openanonymizer#documentation).

Licence: BUSL-1.1, and LGPL-2.1-or-later for the parts derived from python-stdnum ([LICENSE](https://github.com/samtin0x/openanonymizer/blob/main/LICENSE)).
