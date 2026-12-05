# Test fixtures

- `golden/`: the golden fixture, synthetic texts and their expected outputs (`openanonymizer golden-update`
  records them; docs/golden.md).
- `people.json`: synthetic people for `tests/people.rs`.
- `names_model.json`: hand-written texts for the name tagger of Full mode (`tests/names_model.rs`).
- `phone_plan.jsonl.gz`: frozen, see below.

## phone_plan.jsonl.gz (frozen)

The verdicts `tests/phone_plan.rs` replays. The file is frozen: it is not regenerated, and nothing in the
repository needs Python to use it.

- **Source.** Python phonenumbers 9.0.43 (built from libphonenumber 9.0.43, the metadata release
  `tools/gen_phone_metadata.sh` pins), run with seed 1 on synthetic written numbers: the example numbers of every
  description in the metadata, formatted nationally and internationally, with and without the trunk prefix, with
  other separators and mutated (a digit changed, dropped or added), and random digit strings. No corpus text.
- **Records.** Each number is parsed without a region and in a sample of the regions the engine parses in; a
  record holds the parse error, or the calling code, the national significant number, validity, possibility and
  the number type. Trunk records hold each region's national prefix and the match of its national prefix for
  parsing on random digits.
- **Format.** gzip-compressed JSON Lines (no file name, mtime 0, level 9), one JSON array per line.

The fixture was generated once, outside this repository, from phonenumbers 9.0.43. After a metadata upgrade, the test shows which verdicts changed; new upstream verdicts would have to be recorded the same
way, outside this repository, and the fixture replaced as a whole.
