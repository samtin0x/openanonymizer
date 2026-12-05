# Documentation

## Using OpenAnonymizer

| Page | What it covers |
|---|---|
| [Modes and the model](modes.md) | `fast` and `full`, what the model does, its download, cache and offline use |
| [Detectors](detectors.md) | every type the engine reports and the evidence behind it |
| [Limits and failure modes](security.md) | input limits, incomplete scans, keyed placeholders, surrogate safety, the model download |
| [Surrogates](surrogates.md) | fake values of the same type and layout in place of placeholders |
| [Observability](observability.md) | per-call timings and counts, tracing spans |

## How it works

| Page | What it covers |
|---|---|
| [Design](design.md) | the workspace, the detection pipeline, rule files, text handling, concurrency, WASM |
| [Performance](performance.md) | speed, memory and WASM size in both modes, and how to reproduce them |
| [Golden outputs](golden.md) | the fixed outputs that pin the engine's behaviour, and how to change them |

## Maintainers

| Page | What it covers |
|---|---|
| [Releasing](releasing.md) | cutting a release, the workflows, dry runs and recovery |

Building from source, the tests and the commit conventions are in [CONTRIBUTING.md](../CONTRIBUTING.md). Planned work
is tracked as [GitHub issues](https://github.com/samtin0x/openanonymizer/issues?q=is%3Aissue+label%3Aroadmap).
