# Golden outputs

Golden outputs pin the engine's behaviour: the matches and redactions it must produce on fixed sets of texts,
recorded once and compared on every change. This page covers the two golden sets, their file format, how to run the
check and how to record a deliberate change. A change that moves any golden output is either a bug or a deliberate
change of behaviour; a deliberate change updates the golden outputs in the same commit and says why.

## The two golden sets

| Set | Texts | Where | Checked by |
|---|---|---|---|
| Synthetic fixture | the 42 bindings smoke texts and the 121 texts of `synthetic.json`, all self-written (identifiers with valid check digits generated for the purpose, invented names and addresses) | `crates/openanonymizer-core/tests/fixtures/golden` (committed) | `cargo test` (`tests/golden.rs`), in CI on every pull request |
| Development corpus | 34,229 texts in five files: the public PIIMark v1 development split (33,506 texts) and 723 unpublished regression texts | a golden directory outside the repository | `tools/run_golden.sh`, locally |

The corpus is read from paths given at run time. Neither the corpus nor its golden directory, which holds corpus
text, enters the repository: no corpus text in fixtures, tests, docs or reports. The outputs were first recorded
on 30 November 2026 ([below](#the-first-recording)).

## Format

| File | Content |
|---|---|
| `manifest.json` | `{"corpus": [PATH, ...], "today": "YYYY-MM-DD"}`: the corpus files in order (relative paths are relative to the directory) and the date the date-dependent checks use, the day the outputs were recorded |
| `fast.jsonl` | one line per text, in corpus order: `{"set", "i", "spans": [[start, end, type, value, reason], ...]}` with code-point offsets; `set` is the file stem, `i` the index in the file |
| `strict.jsonl` | the same with the strict rule switches on (still Fast mode: no model) |
| `messages.jsonl` | one line per chat request: `{"set", "i", "shape", "req", "out"}`, the request and its redacted `messages`, `findings` and `placeholders` |
| `full.jsonl` (optional) | Full mode ([modes.md](modes.md)): the lines of `fast.jsonl` plus `"judge": [[start, end, group, probability], ...]`, every candidate the judge scored, and, with a tagger model, `"ner": [[start, end, type, score], ...]`, the tagger's entities before the thresholds |

A corpus file is JSON Lines (one object with a `"text"` field per line) or JSON (an array of such objects or of
strings, or a single object). The chat requests are built once, when the outputs are recorded, and stored. `split`
cuts a text inside its first match into two user messages, so the cross-message junction has to find the value
again as `<TYPE>` + `<TYPE>_CONT`. `chat` (every third text) is a user message, an assistant message with the next
text and a user message with two text parts around an image part, to test the shared placeholder mapping.

## Running the check

```sh
OPENANONYMIZER_GOLDEN_DIR=/data/golden tools/run_golden.sh     # the corpus; without the variable: the fixture
openanonymizer golden-check --dir DIR [--corpus PATH]...        # the same, with a built CLI
```

`--corpus` replaces the manifest's file list when the corpus has moved. The check analyses every text in Fast mode, without and with the strict rule switches, on the manifest's date, and
redacts every stored request. A match agrees when its span, type, value and reason are those recorded. Differences
are counted by type and class: same span, other type (`engine_only/type:X`, `golden_only/type:X`); overlapping span
(`overlap`); nothing on the other side (`missing`); or same span, other value or reason. Requests are compared on
their findings and `_CONT` pieces, placeholder tables and redacted messages (byte for byte). The report holds counts
only, and the command exits with status 1 on any difference.

### Full mode

When the directory has `full.jsonl`, the check also runs Full mode. It needs the judge model in
`OPENANONYMIZER_JUDGE_DIR` (else the published model in the cache, see [modes.md](modes.md)) and the official ONNX
Runtime library (`ORT_DYLIB_PATH`, or the library next to the `openanonymizer` binary, as the release archives ship
it). Without the model it fails rather than skip.

```sh
OPENANONYMIZER_JUDGE_DIR=/models/judge ORT_DYLIB_PATH=/opt/onnxruntime/lib/libonnxruntime.so \
  OPENANONYMIZER_GOLDEN_DIR=/data/golden-judge tools/run_golden.sh
```

It compares the spans as above, the candidates by span and group, and their probabilities. Builds of ONNX Runtime
can differ in the last bits, so a span may differ only for a model match whose candidate both sides scored within
1e-3 of the threshold (`near_threshold`), or a name span whose tagger entity scored within 1e-3 of its threshold.
Every other difference fails: `candidate` (the candidates differ), `probability` (a score away from the threshold) or
`rule` (not a model match). The Full mode outputs of the corpus were recorded before the `PERSON` finder existed:
check them with `--no-names`.

## Recording a deliberate change

1. Make the change, run `cargo test` and read every difference the golden fixture reports.
2. Run the golden gate on the corpus and read the counts by type and class: every difference must be one the change
   intends. `openanonymizer dump --corpus PATH OUT.jsonl` writes the engine's spans when one needs a closer look
   (keep `OUT.jsonl` outside the repository).
3. Record the new outputs: `openanonymizer golden-update --dir crates/openanonymizer-core/tests/fixtures/golden`
   and `openanonymizer golden-update --dir /data/golden`; regenerate `bindings/smoke/expected.jsonl` with
   `openanonymizer json bindings/smoke/texts.json` when the smoke texts are affected.
4. Commit the fixture with the change, and say in the commit and the changelog what changed and why, with the
   corpus counts (never corpus text).

## Other recorded expectations

| Check | Command | Size at the first recording |
|---|---|---|
| Checksums: python-stdnum 2.2's verdicts on generated values (`tests/fixtures/stdnum.jsonl.gz`, random synthetic values, frozen), plus recorded verdicts for the validators python-stdnum lacks | `cargo test -p openanonymizer-stdnum` | 120,556 checks, 0 differences |
| Numbering plans: our parser, built from pinned public numbering-plan metadata, against frozen verdicts of phonenumbers 9.0.43 on synthetic numbers (`tests/fixtures/phone_plan.jsonl.gz`) | `cargo test -p openanonymizer-core --test phone_plan` | 223,816 verdicts and 254 plans with 215 calling codes, 0 differences |
| Bindings (Python, WASM, Node, Go) return the engine's JSON byte for byte on the smoke texts | `bindings/smoke/run_all.sh` | 42 texts, byte-identical |

## The first recording

The first recording, on 30 November 2026, held:

| Set | Size |
|---|---|
| Fast mode | 34,923 matches, 128 types |
| Strict rule switches | 36,603 matches, 124 types |
| Chat requests (18,379 split values, 11,407 three-text chats) | 29,786 requests, 97,530 findings |
| Full mode (judge model, official ONNX Runtime 1.32.0 and 1.31.1) | 35,827 matches, 129 types; 12,543 judged candidates |

Deliberate changes have rewritten the golden outputs since: people's names (`PERSON`) in fields, letters, chats and
running text, with name propagation; national identifiers typed by the scheme their label names; numbers wrapped
across a line break; and organisations found by default.
