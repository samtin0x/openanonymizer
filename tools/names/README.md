# The given-name list

`given` in `crates/openanonymizer-core/rules/names.toml` is built from Wikidata, whose structured data is under
CC0 1.0 (see `THIRD_PARTY_NOTICES`). No evaluation text was used to choose the names. To rebuild or refresh it:

```sh
python3 -I tools/names/fetch_main.py  /tmp/wd     # counts per country, labels, instance-of (resumable)
python3 -I tools/names/fetch_extra.py /tmp/wd     # recent names and countries of origin (resumable)
python3 -I tools/names/build_given.py /tmp/wd/wikidata_given_names.json /tmp/wd/wikidata_extra.json \
    700 400 80 /tmp/wd/given.txt
python3 -I tools/names/set_given.py /tmp/wd/given.txt
```

The committed list was retrieved on 1 December 2026 with the settings above:

- the 700 most frequent given names per language (English, Spanish, German, French, Italian, Portuguese), from the
  people with the citizenship of that language's countries (`COUNTRIES` in `fetch_main.py`), each name with its
  label in that language;
- the 400 most frequent given names of people born from 1985 in the United States, the United Kingdom, Australia,
  Canada and Ireland, with English labels;
- the 80 most frequent given names of each of ten countries of origin (Turkey, Morocco, Algeria, Pakistan, India,
  Nigeria, Poland, Romania, Tunisia, Senegal), with English labels.

Only Wikidata items that are given names (`P31`: given name, male, female or unisex given name, and their
variants; `GIVEN_TYPES` in `build_given.py`) with a label of one capitalised word count. `set_given.py` folds the
names, drops the hyphenated ones and "real", and writes about 3,000 names. Rebuilding changes the list as Wikidata
changes: review the diff, and run the golden gate (`docs/golden.md`) and the WASM size check
(`cargo xtask wasm-size`).
