"""Fetch given-name counts from Wikidata (CC0 1.0): for the countries of each of the six languages, the given names
(P735) of people with that citizenship (P27), counted by SPARQL (at most 200,000 people and 2,500 names per
country), then the labels and instance-of (P31) of every name, by the wbgetentities API.

Usage: python3 -I tools/names/fetch_main.py OUTDIR   (writes OUTDIR/wikidata_given_names.json; resumable)

Retrieved for the committed list on 1 December 2026; see tools/names/README.md.
"""
import csv, io, json, os, sys, time, urllib.parse, urllib.request
OUT = sys.argv[1]
UA = "names-list-builder/0.1 (research script)"
COUNTRIES = {"es": ["Q29", "Q96", "Q414", "Q739", "Q298"], "de": ["Q183", "Q40", "Q39"], "fr": ["Q142", "Q31", "Q16"],
             "it": ["Q38"], "pt": ["Q45", "Q155"], "en": ["Q145", "Q27", "Q408", "Q30", "Q664"]}
def get(url, accept):
    for k in range(6):
        try:
            req = urllib.request.Request(url, headers={"Accept": accept, "User-Agent": UA})
            return urllib.request.urlopen(req, timeout=120).read().decode()
        except Exception as e:
            print("retry", e, file=sys.stderr); time.sleep(15)
    raise SystemExit("failed " + url[:100])
counts = {}
for lang, cs in COUNTRIES.items():
    for c in cs:
        f = f"{OUT}/counts_{c}.json"
        if not os.path.exists(f):
            q = ("SELECT ?gn (COUNT(?p) AS ?c) WHERE { { SELECT ?p ?gn WHERE { ?p wdt:P27 wd:%s; wdt:P735 ?gn. } LIMIT 200000 } }"
                 " GROUP BY ?gn ORDER BY DESC(?c) LIMIT 2500") % c
            rows = list(csv.DictReader(io.StringIO(get("https://query.wikidata.org/sparql?" + urllib.parse.urlencode({"query": q}), "text/csv"))))
            json.dump({r["gn"].rsplit("/", 1)[1]: int(r["c"]) for r in rows}, open(f, "w"))
            print(lang, c, len(rows), file=sys.stderr); time.sleep(2)
        counts[c] = json.load(open(f))
qids = sorted({q for d in counts.values() for q in d})
lf = f"{OUT}/labels.json"
labels = json.load(open(lf)) if os.path.exists(lf) else {}
todo = [q for q in qids if q not in labels]
for i in range(0, len(todo), 50):
    ids = "|".join(todo[i:i + 50])
    url = "https://www.wikidata.org/w/api.php?" + urllib.parse.urlencode({"action": "wbgetentities", "ids": ids, "props": "labels|claims", "languages": "en|mul|es|de|fr|it|pt", "format": "json"})
    d = json.loads(get(url, "application/json"))
    for q, e in d.get("entities", {}).items():
        labels[q] = {"labels": {k: v["value"] for k, v in e.get("labels", {}).items()},
                     "types": sorted({c["mainsnak"].get("datavalue", {}).get("value", {}).get("id", "") for c in e.get("claims", {}).get("P31", [])} - {""})}
    if i % 1000 == 0:
        json.dump(labels, open(lf, "w")); print("labels", len(labels), file=sys.stderr)
    time.sleep(0.5)
json.dump(labels, open(lf, "w"))
json.dump({"countries": COUNTRIES, "counts": counts, "labels": labels}, open(OUT + "/wikidata_given_names.json", "w"), ensure_ascii=False)
print("done", len(qids), file=sys.stderr)
