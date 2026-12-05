# OpenAnonymizer for Go

Rules-first redaction of personal data (PII) and secrets in text. Go 1.26+ bindings (cgo) for the OpenAnonymizer engine.

```sh
go get github.com/samtin0x/openanonymizer/bindings/go
```

```go
import openanonymizer "github.com/samtin0x/openanonymizer/bindings/go"

r := openanonymizer.New()            // immutable, safe for concurrent use
out, err := r.RedactJSON("Write to ana.example@example.org")
// out: {"text":"Write to <EMAIL_1>","matches":[...],"complete":true}
```

The package links the static C library `libopenanonymizer.a`. `Open(Options{...})` returns a redactor or the error
that stopped it; `NewWithOptions` hides the error.

| Field of `Options` | Default | Effect |
|---|---|---|
| `Mode` | `ModeFast` | `ModeFast`: rules only. `ModeFull`: rules + [the model](https://huggingface.co/openanonymizer/openanonymizer-model) (about 350 MB, downloaded once). Also `JudgeModel`, `JudgeThreads`, `NamesModel` |
| `MaxInputBytes` | 10 MiB | a larger input fails with `ErrInputTooLarge` |
| `LimitPolicy` | `LimitMask` | if a rule hits its step limit: `LimitMask` (the text becomes `<UNSCANNED_1>`), `LimitRefuse` or `LimitReport` |
| `PlaceholderKey`, `PlaceholderLength` | none, 12 | keyed placeholders `<TYPE_hex>`, stable across calls |
| `Replace`, `SurrogateProfile` | `ReplacePlaceholder`, `SurrogateInvalid` | `ReplaceSurrogate`: fakes of the same type and layout. `SurrogateInvalid` fakes fail validation; `SurrogateValid` ones pass and may be a real person's |
| `NoNames`, `Quasi`, `Special` | `false` | people's names off; quasi-identifiers, special categories on |

Methods: `RedactJSON`, `RedactMessagesJSON` (a chat request, one mapping), `RedactReleaseJSON`, `Manifest`, `Close`.
`DownloadModel(cacheDir)` fetches the model ahead of time. Full mode loads Microsoft's ONNX Runtime from
`ORT_DYLIB_PATH` (set it before the first Full-mode text), the model directory or the system's library path.

Errors: `ErrInvalidUTF8`, `ErrInputTooLarge`, `ErrIncomplete`, `ErrInvalidRequest`, `ErrInvalidMode`,
`ErrInvalidOption`, `ErrJudgeModel`, `ErrModelDownload` (`errors.Is(err, ErrJudgeModel)` holds), `ErrJudge`,
`ErrNoRandom`, `ErrNilRedactor`, `ErrInternal`.

Docs: [modes and the model](https://github.com/samtin0x/openanonymizer/blob/main/docs/modes.md), [surrogates](https://github.com/samtin0x/openanonymizer/blob/main/docs/surrogates.md),
[security](https://github.com/samtin0x/openanonymizer/blob/main/docs/security.md), [all docs](https://github.com/samtin0x/openanonymizer#documentation).

Licence: BUSL-1.1, and LGPL-2.1-or-later for the parts derived from python-stdnum ([LICENSE](https://github.com/samtin0x/openanonymizer/blob/main/LICENSE)).
