# Modes and the model

OpenAnonymizer has two modes:

- **`fast`** (the default) runs the rules only. It loads no model and works everywhere, including WebAssembly.
- **`full`** runs the rules plus one model, **openanonymizer-model** (XLM-RoBERTa, int8, on the CPU). It is on
  [Hugging Face](https://huggingface.co/openanonymizer/openanonymizer-model) under BUSL-1.1, like the engine, and is
  downloaded on first use. No package contains it.

The model does two jobs:

1. **Checking candidates** (the code calls this job "the judge"). The rules find number, code and street shapes
   they cannot confirm. The model scores each one in context and masks it at P(personal) ≥ 0.70.
2. **Tagging names** (["the name tagger"](#the-name-tagger)). It reads running text and finds people's names and
   organisations.

Measured on an x86-64 Linux server (release build, official ONNX Runtime 1.32.0) on the PIIMark v1 development split
(33,506 texts, 4,980 of them harmless). Latency is one text per call on one thread, the model on 4 threads:

| Mode | Names found | Structured PII found (entities / items) | Harmless texts masked | Chat message p50 / p99 | 256-token paragraph p50 / p99 | Page p50 / p99 |
|---|---|---|---|---|---|---|
| `fast` | 54.0% | 93.1% / 87.7% | 6.6% (organisations 0.4 pt) | 0.021 / 0.23 ms | 0.36 / 0.70 ms | 1.13 / 2.18 ms |
| `full` | 85.2% | 94.2% / 89.5% | 11.8% (organisations 1.0 pt) | 4.6 / 21.4 ms | 48 / 86 ms | 111 / 261 ms |

The name tagger reads every text with letters, so it sets Full mode's cost; see [performance.md](performance.md).
The old mode names (`precise`, `strict`, `balanced`) give an error that names the new one. The strict rule
switches (`.strict(true)`, CLI `--strict`) are a separate option, off by default in both modes.

## Using it

| Surface | Mode | Model directory | Threads | ONNX Runtime library | Name tagger |
|---|---|---|---|---|---|
| Rust | `Redactor::builder().mode(Mode::Full)`, then `try_build()` | `.judge_model(dir)` | `.judge_threads(n)` | `.onnxruntime(path)` | `.names_model(NamesModel::Auto \| Always \| Off)` |
| CLI | `--mode full` | `--judge-model DIR` | `--judge-threads N` | `ORT_DYLIB_PATH` | `--names-model auto\|always\|off` |
| Python | `Redactor(mode="full")` | `judge_model=` | `judge_threads=` | `onnxruntime=` | `names_model="auto"` |
| Node | `new Redactor({ mode: "full" })` | `judgeModel` | `judgeThreads` | `onnxruntime` | `namesModel: "auto"` |
| Go | `Open(Options{Mode: ModeFull})` | `Options.JudgeModel` | `Options.JudgeThreads` | `ORT_DYLIB_PATH` | `Options.NamesModel` |
| C | `openanonymizer_redactor_with_mode(r, OPENANONYMIZER_MODE_FULL, dir, threads, &status)` | `dir` (NULL: the variable) | `threads` (0: default) | `ORT_DYLIB_PATH` | `openanonymizer_redactor_with_names_model(r, OPENANONYMIZER_NAMES_MODEL_*)` |
| WASM | `setMode("fast")` only | - | - | - | - |

Threads default to the available cores, at most 8. A redactor has one ONNX session, shared by all its threads;
copies made with `to_builder()` share the loaded model. A Rust embedder can plug in its own scorer with
`.judge(Arc<dyn Scorer>)` and its own tagger with `.tagger(Arc<dyn Tagger>)`.

Errors, with no silent fallback to Fast mode:

| Surface | No model / file missing / offline without cache | Download fails or a file fails its check | The model fails on a text |
|---|---|---|---|
| Rust | `Error::JudgeModel` (`build()` panics, `try_build()` returns it) | `Error::ModelDownload` | `Error::Judge` |
| CLI | exit status 5 | exit status 6 | exit status 5 |
| Python | `JudgeModelError` (a `ValueError`) | `ModelDownloadError` (a `JudgeModelError`) | `JudgeError` |
| Node | `ERR_JUDGE_MODEL` | `ERR_MODEL_DOWNLOAD` | `ERR_JUDGE` |
| Go | `ErrJudgeModel` | `ErrModelDownload` (`errors.Is(err, ErrJudgeModel)` holds) | `ErrJudge` |
| C | `OPENANONYMIZER_ERR_JUDGE_MODEL` | `OPENANONYMIZER_ERR_MODEL_DOWNLOAD` | `OPENANONYMIZER_ERR_JUDGE` |

## What it needs

**The model directory.** A directory with `tokenizer.json` and `model_int8.onnx` (and `config.json`, which
describes the name tagger). Building a redactor in Full mode takes the first of:

1. the directory given as `judge_model` (`--judge-model`, `judgeModel`, `Options.JudgeModel`);
2. the directory in `OPENANONYMIZER_JUDGE_DIR`;
3. the published model in the local cache, when every file is there and passes its SHA-256 check;
4. the published model downloaded into the cache (about 350 MB, once per cache and model revision).

A directory of your own (1 and 2) is used as it is, unchecked. The files load on the first text that needs the
model, or in `try_warm_up()`. The download blocks the constructor. In Node, call `await downloadModel()` first to
keep the event loop free.

**The cache.** The root is `OPENANONYMIZER_CACHE_DIR`, else `openanonymizer` in the platform's cache directory
(`$XDG_CACHE_HOME` or `~/.cache` on Linux, `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows). The model
goes in `<root>/judge/<revision>/`. The repository, revision, SHA-256 and size of each file are pinned in
`crates/openanonymizer-model/src/published.rs`. What a download checks and sends: [security.md](security.md).

**Offline.** `OPENANONYMIZER_OFFLINE=1` (or `HF_HUB_OFFLINE=1`) turns downloading off; only the cache is used.
To prepare an image or an offline machine, download ahead of time:

| Surface | Download into the cache | Returns |
|---|---|---|
| CLI | `openanonymizer model download [--cache-dir DIR]` (`openanonymizer model path` prints the directory; exit status 5 if absent) | prints the directory |
| Rust | `openanonymizer_core::download_model(cache_dir)` (also `cached_model`, `model_cache_dir`) | `Result<PathBuf, Error>` |
| Python | `openanonymizer.download_model(cache_dir=None)` | `pathlib.Path` |
| Node | `downloadModel(cacheDir?)` | `Promise<string>` |
| Go | `openanonymizer.DownloadModel(cacheDir)` | `(string, error)` |
| C | `openanonymizer_download_model(cache_dir, &status)`, freed with `openanonymizer_string_free` | `char *` |

The cache directory argument replaces the cache root. The files also work copied to another machine's cache or to
any directory named by `OPENANONYMIZER_JUDGE_DIR`. For a mirror, `OPENANONYMIZER_MODEL_BASE_URL` replaces
`https://huggingface.co`; it must serve `{base}/openanonymizer/openanonymizer-model/resolve/{revision}/{file}`, and
its files are checked the same way.

**ONNX Runtime.** Full mode loads Microsoft's official ONNX Runtime library (MIT, 1.17 or newer) at run time, once
per process. Nothing is linked at build time, and Fast mode never looks for it.

| Surface | How to get it | Where it is looked for, in order |
|---|---|---|
| Python | `pip install 'openanonymizer[model]'` (installs `onnxruntime` 1.31.1 or newer) | `onnxruntime=`, `ORT_DYLIB_PATH`, the installed `onnxruntime` package, the model directory |
| Node | the optional dependency `onnxruntime-node` (`^1.31.1`), installed with `openanonymizer` | `onnxruntime`, `ORT_DYLIB_PATH`, the installed `onnxruntime-node` package, the model directory |
| CLI | shipped next to the binary in the release archives (1.32.0) | `ORT_DYLIB_PATH`, next to the executable, the model directory, the system search path |
| Rust | install it yourself | `.onnxruntime(path)`, `ORT_DYLIB_PATH`, the model directory, the system search path |
| Go, C | install it yourself | `ORT_DYLIB_PATH` (set before the first Full-mode text), the model directory, the system search path |

The `onnxruntime` wheels cover Linux (glibc 2.28+) on x86-64 and arm64, macOS 14+ on arm64, and Windows on x64 and
arm64. On Linux x64, set `ONNXRUNTIME_NODE_INSTALL=skip` to stop `onnxruntime-node` downloading CUDA providers the
model does not use. The CLI archives for musl and Intel macOS ship no library; the Windows one needs the Microsoft
Visual C++ Redistributable.

Use the official library. Other builds score this int8 model differently (up to 0.45 apart on the development
corpus, flipping 68 decisions at 0.70); the official 1.31.1 and 1.32.0 agree bit for bit. Check a newer version
against the golden outputs ([golden.md](golden.md)) before relying on it.

**The `model` feature.** Model support is the `model` feature of `openanonymizer-core` (crate `openanonymizer-model`,
Rust 1.92). The CLI and all bindings except WebAssembly are built with it; without it, Full mode fails with an error.

## Checking candidates

A candidate is a shape no rule match overlaps: a run of 6 or more digits that is not a date or time (`CARD`,
`PHONE` or `ID` by length and separators), a 6 to 20 character token mixing letters and digits (`ID`), or a
capitalised name next to a street-type word such as "Calle Mayor" or "Hauptstraße" (`ADDRESS`). The model sees each
one with up to 80 characters of context on each side. At 0.70 or above it becomes a match with reason `model`. The
model never changes or removes a rule match. Patterns: `crates/openanonymizer-core/rules/judge.toml`.

## The name tagger

The tagger has four heads (`GIVEN`, `FAMILY`, `ORG`, `LOC`) and reads the whole text in windows of 256 tokens.
Adjacent given and family names make one `PERSON`, returned with `parts` in the JSON result. Places (`LOC`) only
help tell organisations apart and are never masked. A text longer than 64 windows (about 12,000 tokens) is tagged up
to there and counted as `ner_incomplete` in the statistics.

A person is masked at score ≥ 0.80, an organisation at ≥ 0.85. These are the engine's defaults: a model's
`config.json` can carry its own (`tagger.thresholds.strict`), and `ner_thresholds`
(CLI `--ner-thresholds PERSON,ORG`) overrides both.

The rules still filter the tagger's output: placeholders, role words and generic nouns are dropped, and a common
lower-case word ("will", "may") needs a score of 0.95. A whole name found once is masked wherever else it occurs in
the text. Word lists: `rules/ner.toml`.

`names_model` controls the tagger: `auto` (the default) runs it when the model has one, `off` leaves names and
organisations to the rules, and `always` fails without a tagger. People are reported only while the `names`
option is on; organisations always are.

`openanonymizer ner-parity --judge-model DIR REFERENCE.jsonl` checks the tagger against a reference decoder's
output. Full mode is also pinned by golden outputs ([golden.md](golden.md)).
