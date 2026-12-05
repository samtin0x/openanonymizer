# stdnum.jsonl.gz (frozen)

The verdicts `tests/parity.rs` replays. The file is frozen: it is not regenerated, and nothing in the repository
needs Python to use it.

- **Source.** Records of kind `s` (`is_valid`) and `b` (`get_birth_date`) are python-stdnum 2.2's answers, run on
  Python 3.12 with seed 20261129 and today pinned to 2026-11-29 (the date on the first line, which date-dependent
  verdicts hold for). The values are random synthetic strings: about 240 per scheme that python-stdnum calls valid
  (check characters brute-forced until `is_valid` passed), and mutated, formatted and random variants of them. No
  corpus text.
- **Recorded once.** Records of kind `c` (the custom validators of `src/custom.rs`) and `a` (the acronym table)
  cover what python-stdnum lacks; they are expectations written once, not upstream answers.
- **Format.** gzip-compressed JSON Lines (no file name, mtime 0), one flat object per line with ASCII JSON and
  non-ASCII input characters as `\uXXXX` escapes:

  ```text
  {"today": "YYYY-MM-DD"}                                    the date the verdicts hold for
  {"k": "s", "n": scheme, "s": input, "v": 0|1}                stdnum.<scheme>.is_valid (an exception counts as 0)
  {"k": "b", "n": scheme, "s": input, "v": "YYYY-MM-DD"|"-"}   get_birth_date
  {"k": "c", "n": function, "s": input, "v": 0|1}              a custom validator
  {"k": "a", "n": key, "s": input, "v": 0|1|"-"}               the acronym check of `key`
  ```

The fixture was generated once, outside this repository, from python-stdnum 2.2. After a python-stdnum upgrade, new upstream verdicts would have to be recorded the same way, outside this repository, and
the fixture replaced as a whole.
