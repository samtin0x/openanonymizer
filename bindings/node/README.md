# openanonymizer

Rules-first redaction of personal data (PII) and secrets in text. Native Node.js 22+ addon for the OpenAnonymizer
engine. For browsers and edge runtimes, use [`@openanonymizer/wasm`](https://www.npmjs.com/package/@openanonymizer/wasm).

```sh
npm install openanonymizer
```

```js
const { Redactor } = require("openanonymizer");

const r = new Redactor();            // immutable; one instance serves every request
const { text, matches } = JSON.parse(r.redactTextJson("Write to ana.example@example.org"));
// text === "Write to <EMAIL_1>"
```

| Option of `new Redactor({...})` | Default | Effect |
|---|---|---|
| `mode` | `"fast"` | `"fast"`: rules only. `"full"`: rules + [the model](https://huggingface.co/openanonymizer/openanonymizer-model) (about 350 MB, downloaded once). Also `judgeModel`, `judgeThreads`, `onnxruntime`, `namesModel` |
| `maxInputBytes` | 10 MiB | a larger input throws `ERR_INPUT_TOO_LARGE` |
| `limitPolicy` | `"mask"` | if a rule hits its step limit: `"mask"` (the text becomes `<UNSCANNED_1>`), `"refuse"` or `"report"` |
| `placeholderKey`, `placeholderLength` | none, `12` | keyed placeholders `<TYPE_hex>`, stable across calls |
| `replace`, `surrogateProfile` | `"placeholder"`, `"invalid"` | `"surrogate"`: fakes of the same type and layout. `"invalid"` fakes fail validation; `"valid"` ones pass and may be a real person's |
| `names`, `quasi`, `special` | `true`, `false`, `false` | people's names; quasi-identifiers; special categories |

Methods: `redactTextJson`, `redactMessagesJson` (a chat request, one mapping), `redactBatchJson` (all cores),
`redactRelease`, `manifest`, `warmUp`. Offsets are code points and UTF-8 bytes; JS strings index UTF-16 code units.

Full mode runs on ONNX Runtime from the optional dependency `onnxruntime-node`, installed with this package. The
constructor's download blocks the thread: call `await downloadModel()` first. `OPENANONYMIZER_OFFLINE=1` turns
downloading off.

Errors are thrown as `Error`s with a `code`: `ERR_INPUT_TOO_LARGE`, `ERR_INCOMPLETE_SCAN`, `ERR_JUDGE_MODEL`,
`ERR_MODEL_DOWNLOAD`, `ERR_JUDGE`, `ERR_NO_RANDOM`, `ERR_INTERNAL`, or `InvalidArg` for a bad option or chat request.

Docs: [modes and the model](https://github.com/samtin0x/openanonymizer/blob/main/docs/modes.md), [surrogates](https://github.com/samtin0x/openanonymizer/blob/main/docs/surrogates.md),
[security](https://github.com/samtin0x/openanonymizer/blob/main/docs/security.md), [all docs](https://github.com/samtin0x/openanonymizer#documentation).

Licence: BUSL-1.1, and LGPL-2.1-or-later for the parts derived from python-stdnum ([LICENSE](https://github.com/samtin0x/openanonymizer/blob/main/LICENSE)).
