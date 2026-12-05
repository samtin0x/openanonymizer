# OpenAnonymizer C ABI

Rules-first redaction of personal data (PII) and secrets in text. A C interface to the OpenAnonymizer engine, as a
static and a shared library with the header
[`openanonymizer.h`](https://github.com/samtin0x/openanonymizer/blob/main/bindings/c/openanonymizer.h).

Download `libopenanonymizer` and `openanonymizer.h` from
[GitHub Releases](https://github.com/samtin0x/openanonymizer/releases). Link the static library with `-lm`, plus
`-lgcc_s -lutil -lrt -lpthread -ldl` on Linux and `-framework CoreFoundation -framework Security` on macOS.

```c
#include "openanonymizer.h"

OpenAnonymizerRedactor *r = openanonymizer_redactor_new();  /* immutable, thread-safe */
const char *text = "Write to ana.example@example.org";
int32_t status;
char *json = openanonymizer_redact_json(r, text, strlen(text), &status);
if (json) { puts(json); openanonymizer_string_free(json); }  /* {"text":"Write to <EMAIL_1>",...} */
openanonymizer_redactor_free(r);
```

Strings are UTF-8. Free returned strings with `openanonymizer_string_free` and redactors with
`openanonymizer_redactor_free`. Each `openanonymizer_redactor_with_*` call returns a new redactor; `r` is unchanged.

| Option | Default | Set with |
|---|---|---|
| Mode | `OPENANONYMIZER_MODE_FAST` | `openanonymizer_redactor_with_mode(r, OPENANONYMIZER_MODE_FULL, judge_model, judge_threads, &status)`: rules + [the model](https://huggingface.co/openanonymizer/openanonymizer-model) (about 350 MB, downloaded once) |
| Input limit | 10 MiB | `max_input_bytes` of `openanonymizer_options_default()`, passed to `openanonymizer_redactor_new_with` |
| Step limit | `OPENANONYMIZER_LIMIT_MASK` | `limit_policy`: `OPENANONYMIZER_LIMIT_MASK` (the text becomes `<UNSCANNED_1>`), `OPENANONYMIZER_LIMIT_REFUSE` or `OPENANONYMIZER_LIMIT_REPORT` |
| Keyed placeholders | off | `openanonymizer_redactor_with_placeholder_key(r, key, key_len, length)`: `<TYPE_hex>`, `length` 8 to 16 (0: 12) |
| Surrogates | `OPENANONYMIZER_REPLACE_PLACEHOLDER` | `openanonymizer_redactor_with_replace(r, OPENANONYMIZER_REPLACE_SURROGATE, profile, &status)`: fakes of the same type and layout. `OPENANONYMIZER_SURROGATE_INVALID` (default) fakes fail validation; `OPENANONYMIZER_SURROGATE_VALID` ones pass and may be a real person's |
| Names and categories | names on | `openanonymizer_redactor_with_categories(r, names, quasi, special)`; `openanonymizer_redactor_with_names_model(r, OPENANONYMIZER_NAMES_MODEL_*)` |

Calls: `openanonymizer_redact_json`, `openanonymizer_redact_messages_json` (a chat request, one mapping),
`openanonymizer_redact_release_json`, `openanonymizer_manifest_json`. `openanonymizer_download_model(cache_dir,
&status)` fetches the model ahead of time. Full mode loads Microsoft's ONNX Runtime from `ORT_DYLIB_PATH`, the model
directory or the system's library path.

On failure a call returns NULL; a call that takes `status` sets it to `OPENANONYMIZER_ERR_NULL_ARG`,
`OPENANONYMIZER_ERR_INVALID_UTF8`, `OPENANONYMIZER_ERR_INTERNAL`, `OPENANONYMIZER_ERR_INVALID_REQUEST`,
`OPENANONYMIZER_ERR_INPUT_TOO_LARGE`, `OPENANONYMIZER_ERR_INCOMPLETE`, `OPENANONYMIZER_ERR_JUDGE_MODEL`,
`OPENANONYMIZER_ERR_JUDGE`, `OPENANONYMIZER_ERR_INVALID_MODE`, `OPENANONYMIZER_ERR_MODEL_DOWNLOAD`,
`OPENANONYMIZER_ERR_INVALID_OPTION` or `OPENANONYMIZER_ERR_NO_RANDOM`. No panic crosses the ABI.

Docs: [modes and the model](https://github.com/samtin0x/openanonymizer/blob/main/docs/modes.md), [surrogates](https://github.com/samtin0x/openanonymizer/blob/main/docs/surrogates.md),
[security](https://github.com/samtin0x/openanonymizer/blob/main/docs/security.md), [all docs](https://github.com/samtin0x/openanonymizer#documentation).

Licence: BUSL-1.1, and LGPL-2.1-or-later for the parts derived from python-stdnum ([LICENSE](https://github.com/samtin0x/openanonymizer/blob/main/LICENSE)).
