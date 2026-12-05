# openanonymizer

Rules-first redaction of personal data (PII) and secrets in text. Python 3.11+ bindings for the OpenAnonymizer engine.

```sh
pip install openanonymizer             # Fast mode
pip install 'openanonymizer[model]'    # Full mode: adds ONNX Runtime
```

```python
from openanonymizer import Redactor

r = Redactor()                       # immutable, thread-safe; releases the GIL
text, matches = r.redact_text("Write to ana.example@example.org")
print(text)                          # Write to <EMAIL_1>
```

| Option | Default | Effect |
|---|---|---|
| `mode` | `"fast"` | `"fast"`: rules only. `"full"`: rules + [the model](https://huggingface.co/openanonymizer/openanonymizer-model) (about 350 MB, downloaded once). Also `judge_model`, `judge_threads`, `onnxruntime`, `names_model` |
| `max_input_bytes` | 10 MiB | a larger input raises `InputTooLargeError` |
| `limit_policy` | `"mask"` | if a rule hits its step limit: `"mask"` (the text becomes `<UNSCANNED_1>`), `"refuse"` or `"report"` |
| `placeholder_key`, `placeholder_length` | none, `12` | keyed placeholders `<TYPE_hex>`, stable across calls |
| `replace`, `surrogate_profile` | `"placeholder"`, `"invalid"` | `"surrogate"`: fakes of the same type and layout. `"invalid"` fakes fail validation; `"valid"` ones pass and may be a real person's |
| `names`, `quasi`, `special` | `True`, `False`, `False` | people's names; quasi-identifiers; special categories |
| `cross_message` | `True` | in a chat request, find values split across two user messages |

Methods: `redact_text`, `redact`, `analyze`, `redact_text_json`, `redact_batch_json` (all cores), `redact_messages`
and `redact_messages_json` (a chat request, one mapping), `redact_release`, `manifest`, `warm_up`. `download_model()`
fetches the model ahead of time; `OPENANONYMIZER_OFFLINE=1` turns downloading off. `redact_batch_json` uses a thread
pool that does not survive `fork()`: in a forking server, call it only in the children.

Errors: `InputTooLargeError`, `IncompleteScanError`, `JudgeModelError`, `ModelDownloadError` (a `JudgeModelError`)
and `NoRandomError` are `ValueError`s; `JudgeError` is a `RuntimeError`.

Docs: [modes and the model](https://github.com/samtin0x/openanonymizer/blob/main/docs/modes.md), [surrogates](https://github.com/samtin0x/openanonymizer/blob/main/docs/surrogates.md),
[security](https://github.com/samtin0x/openanonymizer/blob/main/docs/security.md), [all docs](https://github.com/samtin0x/openanonymizer#documentation).

Licence: BUSL-1.1, and LGPL-2.1-or-later for the parts derived from python-stdnum ([LICENSE](https://github.com/samtin0x/openanonymizer/blob/main/LICENSE)).
