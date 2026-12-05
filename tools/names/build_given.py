"""Build the given-name list from the Wikidata counts of fetch_main.py and fetch_extra.py: per language, the names
ranked by their mean share of each country's count, with the label in that language; the recent and
country-of-origin names with their English labels. Only items that are given names (P31) with a label of one
capitalised word (or two joined by a hyphen) count.

Usage: python3 -I tools/names/build_given.py MAIN.json EXTRA.json N_LANG N_RECENT N_ORIGIN OUT.txt
The committed list: N_LANG=700 N_RECENT=400 N_ORIGIN=80.
"""
import json, re, sys, unicodedata
from collections import defaultdict
main = json.load(open(sys.argv[1])); extra = json.load(open(sys.argv[2]))
N, NM, ND = int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
labels = dict(main["labels"]); labels.update(extra["labels"])
GIVEN_TYPES = {"Q202444", "Q11879590", "Q3409032", "Q12308941", "Q1243157", "Q18972207", "Q18972245", "Q19838177", "Q110874"}
SHAPE = re.compile(r"^[A-ZÀ-ÖØ-Þ][a-zà-öø-ÿ]{2,}(?:-[A-ZÀ-ÖØ-Þ][a-zà-öø-ÿ]+)?$")
def label(q, lang):
    L = labels.get(q, {}).get("labels", {})
    return L.get(lang) or L.get("mul") or L.get("en")
def ranked(count_dicts, lang):
    score = defaultdict(float)
    for counts in count_dicts:
        tot = sum(counts.values()) or 1
        for q, n in counts.items():
            info = labels.get(q)
            if not info or not (set(info["types"]) & GIVEN_TYPES):
                continue
            l = label(q, lang)
            if not l or not SHAPE.match(l):
                continue
            score[unicodedata.normalize("NFC", l)] += n / tot / len(count_dicts)
    return [n for n, _ in sorted(score.items(), key=lambda kv: (-kv[1], kv[0]))]
names = set()
for lang, cs in main["countries"].items():
    names |= set(ranked([main["counts"][c] for c in cs if c in main["counts"]], lang)[:N])
modern = [v for k, v in extra["counts"].items() if k.startswith("modern_")]
names |= set(ranked(modern, "en")[:NM])
for k, v in extra["counts"].items():
    if k.startswith("diaspora_"):
        names |= set(ranked([v], "en")[:ND])
names = sorted(names)
open(sys.argv[6], "w").write("\n".join(names) + "\n")
print(len(names), "names,", sum(len(n) + 1 for n in names), "bytes", file=sys.stderr)
