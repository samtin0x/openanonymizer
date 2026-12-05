# Security policy

OpenAnonymizer is used to keep personal data and secrets out of logs, prompts and third-party services, so a
missed detection can be a security issue too.

## Supported versions

The latest minor version receives security fixes. Fixes are made on `main` and released as patch versions.

## Reporting a vulnerability

Please report privately, not in a public issue:

- through GitHub's private vulnerability reporting ("Security" tab, "Report a vulnerability"), or
- by contacting the repository owner directly.

Include what you found, how to reproduce it (with synthetic data only: never send real personal data or live
credentials) and its impact. We aim to acknowledge a report within 5 working days and to agree on a disclosure
date with you.

## What counts

[docs/security.md](docs/security.md) describes the engine's limits and failure modes (input size, the backtracking
engine's step limit, dates, memory): behaviour documented there is by design, not a vulnerability.

- Memory-safety or soundness problems in the engine or the bindings (the C ABI, napi, PyO3, wasm-bindgen layers).
- Inputs that crash the engine or make it run far longer than normal (regex backtracking, pathological texts).
- Systematic misses: a class of well-formed values of a supported type that is never detected, or redacted
  output that still leaks the value (offsets, placeholders, the JSON).
- Anything that makes the engine send data anywhere: it must never perform I/O on the text it processes.

Detection quality issues that are not systematic (a single unusual value missed) are ordinary bugs: open an issue
with a synthetic example.
