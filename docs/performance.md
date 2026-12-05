# Performance

This page gives the engine's speed, memory and WASM size in both modes, how they were measured and how to reproduce
them. It also lists what was tried and dropped, and what is still open. It holds numbers only, never corpus text.

Fast mode is measured mostly by retired instructions per text on a laptop, because instruction counts stay stable
under load where wall-clock time does not. Full mode is measured by latency on an x86-64 Linux server, because the
model dominates its cost.

## At a glance

Per-text latency, p50 / p95 / p99, steady state, one text per call on one calling thread (setup under
[Full mode](#full-mode)):

| Corpus | `fast` | `full` |
|---|---|---|
| Chat messages (5,198) | 0.021 / 0.14 / 0.23 ms | 4.6 / 14.0 / 21.4 ms |
| 256-token paragraphs (912) | 0.36 / 0.62 / 0.70 ms | 48 / 72 / 86 ms |
| Document pages (656) | 1.13 / 1.90 / 2.18 ms | 111 / 204 / 261 ms |

Fast mode handles tens of thousands of texts per second across threads ([Fast mode](#fast-mode)). Full mode costs
what its model costs: the name tagger reads every text with letters, so every text pays at least one model run.

## Full mode

Measured on an x86-64 Linux server: release build, official ONNX Runtime 1.32.0, one text per call on one calling
thread, the model on 4 ONNX Runtime threads, pinned to five cores with `taskset`, `nice 15`, the machine otherwise
quiet:

```sh
openanonymizer bench --corpus C --judge-threads 4 --threads 1
```

The model is the schema 2 model (int8, 336 MB: the judge and the name tagger). The schema 1 judge has no tagger.
p50 / p95 / p99 per text, steady state:

| Corpus | `fast` | `full`, schema 1 judge (no tagger) | `full`, schema 2 model (judge and tagger, the default) |
|---|---|---|---|
| Chat messages (5,198) | 0.021 / 0.14 / 0.23 ms | 0.029 / 0.26 / 6.2 ms | **4.6 / 14.0 / 21.4 ms** |
| 256-token paragraphs (912) | 0.36 / 0.62 / 0.70 ms | 7.0 / 32.9 / 46.4 ms | **48 / 72 / 86 ms** |
| Document pages (656) | 1.13 / 1.90 / 2.18 ms | 17.1 / 85.8 / 145 ms | **111 / 204 / 261 ms** |

- **Throughput, one thread:** 73 chat messages, 6.2 paragraphs or 3.0 pages per second with the schema 2 model;
  1,980, 38 and 13.7 with the schema 1 judge.
- **Start-up:** loading the model and tagging the first text takes 0.84 to 1.06 s.
- **Memory:** the benchmark peaks at 1.28 to 1.30 GB resident, against 1.16 to 1.19 GB with the schema 1 judge and
  0.35 to 0.41 GB in Fast mode.

### Where the time goes

`openanonymizer stats --mode full`, per text, with a build that also timed the model calls (the three corpora at
once on separate cores, so the totals run 5 to 10% above the latency table's means):

| | Chat messages | 256-token paragraphs | Document pages |
|---|---|---|---|
| rules | 0.21 ms | 1.2 ms | 2.3 ms |
| judge: calls per text, inputs per call, tokens per input | 0.026, 1.2, 49 | 0.61, 2.5, 60 | 0.82, 4.8, 62 |
| judge: model time per call | 7.2 ms | 15.5 ms | 28.3 ms |
| tagger: windows per text, tokens per window, padding | 1.0, 46, 0.3% | 2.0, 161, 37% | 3.8, 229, 9.4% |
| tagger: model time per text | 5.5 ms | 42.4 ms | 87.8 ms |
| tokenising (tagger, per text) | 0.13 ms | 0.64 ms | 1.3 ms |
| the rest of a tagging call (windows, softmax, copies) | 0.02 ms | 0.05 ms | 0.08 ms |

The model runs are nearly all of it. Tokenising, the window plan, the decoder and the filters are each under 1.5%.
Full mode skips a text without a run of two letters outside the matches, but only one page of the three corpora has
none, so the skip barely fires here.

**One path per call.** The schema 2 network shares its embeddings and encoder layers 0 to 3. The judge then has its
own layers 4 to 11 and head, and the tagger its own eight layers and token head. ONNX Runtime runs every node of a
graph whatever outputs a call asks for, so the model is exported with an int64 `task` input and an `If` node over
it, and the engine sets `task` on each call (`0` judge, `1` tagger). Each call runs 12 layers, the same as the
schema 1 judge. Keep the initializers in the main graph when exporting: kept in the branches, they also stay in the
node's attribute, which costs 170 MB more memory.

**Left out because they change the scores.** The int8 network computes each activation's quantisation scale over
the whole batch, padding included. A 256-token paragraph is one full window (254 body tokens) plus a short one
padded to 256 in the same batch, so 37% of the tagger's rows are padding. Tagging the short window alone would cut a
paragraph's tagging by about 35%, but over 40 paragraphs it moved probabilities by up to 0.58 and changed 87 tags.
The batches stay a function of the text alone, so its scores do too. Less overlap between windows and shorter
windows for short texts also change scores. A skip gate on capitalisation would drop lower-case names.

### ONNX Runtime threads

The session uses every graph optimisation, sequential execution and one inter-op thread, with ONNX Runtime's
default arena and memory patterns. `judge_threads` sets the intra-op threads; the default is the available cores, at
most 8. One model call, median of repeated runs on the same server (Python, ONNX Runtime 1.32.0):

| intra-op threads | tagging, 34 tokens | tagging, 148 tokens | tagging, 2 windows of 256 | judge, 3 inputs of 60 |
|---|---|---|---|---|
| 1 | 10.1 ms | 35.8 ms | 131 ms | 43.7 ms |
| 2 | 5.9 ms | 19.8 ms | 69.4 ms | 24.1 ms |
| 4 | 4.3 ms | 11.6 ms | 39.4 ms | 14.6 ms |
| 8 | 3.6 ms | 8.0 ms | 25.5 ms | 10.3 ms |

A call keeps scaling up to 8 threads (1.2 to 1.5 times faster than 4). A redactor runs one model call at a time, so
to serve many requests at once, use more redactors with fewer threads each.

## Fast mode

Measured on an Apple Silicon laptop with 8 performance and 4 efficiency cores, over the 33,506-text development
split of the golden corpus ([golden.md](golden.md)). Builds were compared A/B, run alternately. Other work kept the
load average between 3 and 22 during the runs, so the wall-clock rows are noisy; instructions and peak memory are
the reliable rows.

| metric | value |
|---|---|
| matches per pass over the development split | 50,654 (51,154 with organisations) |
| instructions per text, 1 thread, steady state | 1,390k |
| start-up, warm-up and one pass (`loop 0 1`), instructions | 82.6 G |
| steady-state throughput, 1 / 4 / 12 threads (`loop 2 T`, best of 3) (1) | 7,434 / 24,448 / 42,956 texts/s |
| `bench`: steady state, p50 / p95 / p99, mean (1) | 0.044 / 0.70 / 0.95, 0.143 ms |
| `bench`: first pass after `warm_up()`, p50 / p95 / p99, mean (1) | 0.052 / 0.78 / 1.18, 0.185 ms |
| `bench`: first call / `warm_up()` (2) | 0.14 / 0.23 s |
| `bench --cold`: first pass without `warm_up()`, p99, max (2) | 1.09 ms, 57 ms |
| peak memory, `loop 0 1` (1 thread, median of 3) (1) | 0.74 GB |
| peak memory, `loop 2 4` / `loop 2 12` / `loop 2 16` / `loop 2 32` (2) | 1.03 / 1.49 / 1.69 / 2.28 GB |
| memory per thread past the first (2) | 89 MB at 4 threads, 66 MB at 12 |
| WASM size, raw / gzip -9 | 4,089,733 / 1,490,024 bytes |

- (1) Measured before names in running text and name propagation, which add 10.5% instructions per text.
- (2) Measured before any name finder: the `PERSON` finder added 14.1% instructions per text and no measurable peak
  memory, names in running text 10.5% more.
- All rows were measured before organisations were always found. On the server, finding them costs 5 to 20% more at
  p50 (0.017 to 0.021 ms per chat message).

### Where the time goes

`openanonymizer stats`, after warm-up, microseconds per text. Stages nest, so the shares overlap. Measured before
the name finders, which add about 12.7 µs per text (`persons`; the opt-in `quasi` and `special` add 0.3 and 0.1):

| stage | µs / text | share |
|---|---|---|
| `ids` (the identifier finders on the input) | 29.3 | 24% |
| `typed` (includes `registry` and `intl_phones`) | 26.9 | 22% |
| `ids_noise` (the identifier finders on the noise view, about 1 text in 3) | 26.1 | 22% |
| `registry` | 16.8 | 14% |
| `addresses` | 11.8 | 10% |
| `cues` | 10.7 | 9% |
| `noise_view` | 9.0 | 7% |
| `contextual` | 7.9 | 7% |
| `national_phones` | 6.9 | 6% |
| `cues_view` | 6.4 | 5% |
| `contact`, `document`, `secrets`, `birth_date`, `device`, `companies` | 5.5, 4.4, 4.4, 3.1, 2.8, 2.7 | |
| `partials`, `labelled_partials`, `id_labels`, `cards`, `ibans`, `network` | 1.9, 1.7, 1.7, 1.7, 1.4, 1.3 | |
| everything else | < 1.7 each | |
| total | 121.0 | |

The person finders split every text into words once, shared by the running-text rule and propagation. Each
capitalised word is folded and looked up in the given-name list. A text with a name, an e-mail address or a username
is scanned once more for the words to propagate.

### Threads and memory

A regex builds its engines on first use. Anchored searches, which most rules make, run on the forward NFA;
unanchored ones run on the meta engine. Each regex keeps its search state per thread. An engine
whose automata take 256 KiB or more keeps its state in a pool of its own instead, holding only as many states as
threads search it at the same moment; this costs a lock round trip per search of a large regex (about 3% more CPU
cycles at 12 threads, up to 7% at 4).

After one pass on one thread the heap holds about 600 MB: about 300 MB of compiled automata (170 MB of forward NFAs,
85 MB of meta engines, 40 MB of backtracking-engine delegates) and about 270 MB of one thread's search state. Every
live thread that runs the engine adds its own search state, so bound the number of threads: one pool sized to the
cores ([security.md](security.md)).

`warm_up()` builds the cue-dispatch engines and runs its texts on the rayon pool (with the `parallel` feature). The
helper threads keep none of the search states they create.

### Chat requests

`redact_messages` analyses every text once, as `analyze` does, and each pair of consecutive user texts once more, on
the joined window (at most 200 code points of each side). A request with n user texts costs n + (n - 1) analyses of
its user texts; `cross_message(false)` brings it back to n. One junction costs about 936k instructions, about one
more analysis of a short text.

### Identifier-dense input

Overlap checks use sorted span indexes, so text dense with identifiers stays linear. One call of the release CLI,
start-up included, on synthetic input:

| input | time |
|---|---|
| `DNI 48213067F, ` repeated, 1 / 4 MiB | 1.1 / 3.6 s |
| a line of 14 kinds of values repeated, 1 / 4 / 10 MiB | 2.5 / 5.8 / 12.6 s |
| spelled-out digits, 1 MiB | 1.0 s |
| `1 1 1 ...`, 1 MiB | 5.1 s |

The input size limit and the step limit of the backtracking engine are in [security.md](security.md).

### WASM size

The budget is 4.5 MB raw and 1.5 MB gzip ([design.md](design.md)). `cargo xtask wasm-size` checks it in CI and in the
release workflow. Three build choices keep the module under it:

- The rule files are embedded without their comment lines and indentation (`crates/openanonymizer-core/build.rs`):
  about 10 KB of gzip size.
- The shared word-list lookups (`Words::has`, `fold_word`, `fold_into`) are not inlined at each call in the WASM
  build: about 5 KB.
- The TOML and regex parsers, which run once at start-up, are built for size (`opt-level = "s"`,
  `[profile.release.package.*]` in `Cargo.toml`): about 15 KB.

## How it was measured

- **Instructions and cycles per text:** `/usr/bin/time -l openanonymizer loop N T` minus `loop 0 T` (warm-up plus one
  untimed pass alone), divided by N x 33,506; best of 3 with N = 3. The untimed pass runs on the same pool as the
  timed ones, so each worker's per-thread caches are warm.
- **Throughput:** `loop 2 T` (one persistent pool, after warm-up and an untimed pass), builds run alternately, best
  of 3 rounds.
- **`bench`:** two runs of each build, alternating; best value per metric. It builds a fresh rayon pool per thread
  count and times one pass, so its batch numbers include cold per-thread caches. `bench --cold` times the first pass
  without `warm_up()`.
- **Peak memory:** "peak memory footprint" of `/usr/bin/time -l` (it also counts pages macOS has compressed, so it is
  the steadier figure under load); peak RSS is its "maximum resident set size".
- **Allocations:** `openanonymizer allocs` from a `--features count-alloc` build (a counting global allocator).
- **WASM:** `wasm-pack build --release --target nodejs`, as `bindings/smoke/run_all.sh` does.
- **Exactness:** a performance change must leave the golden outputs unchanged ([golden.md](golden.md)).

To reproduce:

```sh
export OPENANONYMIZER_BENCH_CORPUS=/path/to/corpus.jsonl
cargo build --release -p openanonymizer-cli
/usr/bin/time -l ./target/release/openanonymizer loop 0 1   # start-up + one untimed pass
/usr/bin/time -l ./target/release/openanonymizer loop 3 1   # the same + 3 timed passes
./target/release/openanonymizer loop 2 8                     # steady-state throughput on 8 threads
./target/release/openanonymizer bench                        # latency, warm-up, batch throughput
./target/release/openanonymizer stats                        # time per stage, compile time per family
cargo build --release -p openanonymizer-cli --features count-alloc && ./target/release/openanonymizer allocs
```

## Tried and dropped

| attempt | result | why dropped |
|---|---|---|
| lazy DFA cache of 4 MiB per regex (8 MiB kept) | throughput -27% on 1 thread, peak memory 1.75 → 2.08 GB | below its minimum capacity the meta engine builds no lazy DFA for the largest patterns and falls back to the PikeVM |
| lazy DFA cache of 2 MiB per regex | throughput -58% | as above |
| a per-thread budget (128 / 256 / 384 MiB) after which every regex rebuilds its state on that thread | throughput down to 543-980 texts/s on 1 thread at 128 MiB; peak memory 1.9-2.0 / 7.3-7.8 GB | rebuilding thrashes: the state created with each cache is already most of the budget |
| no meta engine for unanchored searches (lazy DFAs and a literal prefilter instead) | instructions +9% | peak memory within 10 MB of the kept design |
| 32 MB lazy DFA cache instead of 8 MB | instructions +12% | slower and more memory |
| one combined gate over the 32 registry layouts | instructions +6.5% | the combined DFA thrashes its cache |
| registry: an anchored match at every token start | instructions +35% | per-call overhead outweighs the scans it replaces |
| a relaxed-regex pre-check before backtracking `match` / `fullmatch` | instructions +1%, cycles +15% | costs about as much as the call it avoids |
| `target-cpu=native` | instructions +1% | nothing to vectorise |
| WASM `wasm-opt -O3` instead of `-Oz` | larger, no faster | |

The per-thread state is mostly what the engines allocate for the large word lists, not lazy DFA growth that a cap
could trade for speed. Bounding the number of threads that run the engine is what bounds the memory. LTO,
`codegen-units = 1` and `opt-level = 3` are set.

## Open

- The noise view re-runs the whole identifier pipeline on about a third of the texts (31% of the time). The fix is
  reusing the identity view's work on stretches the view did not change.
- The registry makes 32 unanchored layout scans per text with digits (22%); both simple fixes above lost.
- Start-up: serialising the DFAs at build time would remove most of the compiles, which take about 2 s of CPU time.
- Memory: one thread peaks at about 0.76 GB, half of it compiled automata (mostly the NFAs of the large Unicode word
  lists and their counted `[\p{L}\p{N}_]{0,n}` endings) and half search state that follows their size. Going lower
  needs smaller NFAs (fewer or smaller word-list patterns), or dropping and rebuilding the state of rarely used
  engines, a latency / memory trade-off of its own.
- The candidate-start search for long counted repetitions costs one anchored match per candidate start. It is linear
  for `secrets._VALUE`, whose lookbehind admits only the first character of a run; a pattern whose lookbehind admits
  every start of a long run would make it quadratic in the run length.
- The fancy-regex prefilter stands in for a backreference with "any text without a newline". A backreferenced group
  that can capture `\n` could make it skip a real match. It never happens on the corpora, and the literal gates
  refuse patterns with backreferences.
- The backtrack-limit risk of [design.md](design.md) remains for the patterns still on fancy-regex.
