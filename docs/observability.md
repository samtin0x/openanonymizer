# Observability

The engine can report where the time of one call goes, how much regex compilation costs at start-up, and, with a
cargo feature, emit a `tracing` span per pipeline stage. All of it is opt-in and costs nothing measurable when off.
Stats are available from Rust and the CLI; the bindings do not expose them yet.

## Per-call stats

```rust
use openanonymizer::Redactor;

let (found, stats) = Redactor::new().analyze_with_stats("Mi DNI es 12345678Z")?;
assert_eq!(stats.matches["ES_DNI"], 1);
println!("{}", serde_json::to_string(&stats)?);
```

`Redactor::analyze_with_stats(text)` returns the same `Analysis` as `analyze(text)` plus an `observe::Stats` record.
Collection is on for that call only, on the calling thread. It nests and is panic-safe. `Stats::merge(&other)` adds
records together to aggregate a corpus.

| field | meaning |
|---|---|
| `total_ns` | wall time of the whole call |
| `stages` | stage name -> `Stage { ns, calls }` |
| `counts` | candidate counts per detector or pass, `cue_items`, `registry_candidates`, `resolve_in`, `resolve_out` |
| `matches` | final matches per entity type |

Stages follow the pipeline ([design.md](design.md)): `prep`, `emails`, `cues`, `addresses`, `ids` (with
`typed`, `registry`, `intl_phones`, `contextual`, `national_phones`, `ibans`, `companies`, `cards`, `labelled`
inside it), `partials`, `labelled_partials`, the views (`spoken_view`, `ids_spoken`, `noise_view`, `ids_noise`,
`cues_view`), the category finders (`birth_date`, `network`, `device`, `document`, `secrets`, `contact`,
`persons`, `orgs`, `quasi`, `special`), `resolve`, `scheme_labels`, `id_labels`, `card_expiry`, and in `full`
mode `judge` and `ner`. Stages nest, so their times overlap, and the identifier stages run again on each view.

## Regex compile stats

`observe::compile_stats()` returns, per pattern family, the number of regex compiles (`patterns`) and their total
time (`ns`) since the process started. Families: `module rules`, `inline`, `cue dispatch`, `per-language cues`,
`registry layouts`, `secret rules`, `lazy variants`. Compiles are rare, so they are always recorded.

## Tracing spans

With the `tracing` feature (on `openanonymizer`, `openanonymizer-core` or the CLI), every stage opens a trace-level
span: target `openanonymizer`, span name `stage`, field `name` = the stage name. Any `tracing` subscriber can
record them, for example as a flame chart.

```toml
openanonymizer = { version = "0.1", features = ["tracing"] }
```

## CLI

`openanonymizer stats [--corpus PATH]...` aggregates `analyze_with_stats` over a corpus and prints time and calls
per stage, the counts, matches per type, compile stats and the overhead of collecting. Without `--corpus` it reads
`OPENANONYMIZER_BENCH_CORPUS`. The output has numbers only, no corpus text. Other measurement commands (`loop`,
`allocs`, `prefixes`, `profile`) are described in [performance.md](performance.md).

## Cost and WASM

Measured as retired instructions per text, single thread ([performance.md](performance.md)): stats compiled in but
not collecting, +0.04% (within noise); `tracing` feature with no subscriber, +0.2%; collecting, a wall-time ratio
between 0.99 and 1.04 over a corpus pass.

`wasm32-unknown-unknown` has no clock, so stats there have calls and counts but every time is 0.
