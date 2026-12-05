"""Fetch more given-name counts from Wikidata (CC0 1.0): people born from 1985 in five English-speaking countries
(recent names) and people with the citizenship of ten countries of origin of residents of the six languages'
countries. Labels and instance-of as in fetch_main.py.

Usage: python3 -I tools/names/fetch_extra.py OUTDIR   (writes OUTDIR/wikidata_extra.json; resumable)

Retrieved for the committed list on 1 December 2026; see tools/names/README.md.
"""
import csv, io, json, os, sys, time, urllib.parse, urllib.request
OUT = sys.argv[1]
UA = "names-list-builder/0.1 (research script)"
def get(url, accept):
    for k in range(6):
        try:
            req = urllib.request.Request(url, headers={"Accept": accept, "User-Agent": UA})
            return urllib.request.urlopen(req, timeout=120).read().decode()
        except Exception as e:
            print("retry", e, file=sys.stderr); time.sleep(15)
    raise SystemExit("failed " + url[:100])
JOBS = {}
for c in ["Q30", "Q145", "Q408", "Q16", "Q27"]:
    JOBS["modern_" + c] = ("SELECT ?gn (COUNT(?p) AS ?c) WHERE { { SELECT ?p ?gn WHERE { ?p wdt:P27 wd:%s; wdt:P569 ?b; wdt:P735 ?gn."
                           " FILTER(?b >= \"1985-01-01\"^^xsd:dateTime) } LIMIT 150000 } } GROUP BY ?gn ORDER BY DESC(?c) LIMIT 1500") % c
for c in ["Q43", "Q1028", "Q262", "Q843", "Q668", "Q1033", "Q36", "Q218", "Q948", "Q1041"]:
    JOBS["diaspora_" + c] = ("SELECT ?gn (COUNT(?p) AS ?c) WHERE { { SELECT ?p ?gn WHERE { ?p wdt:P27 wd:%s; wdt:P735 ?gn. }"
                             " LIMIT 100000 } } GROUP BY ?gn ORDER BY DESC(?c) LIMIT 600") % c
counts = {}
for name, q in JOBS.items():
    f = f"{OUT}/counts_{name}.json"
    if not os.path.exists(f):
        rows = list(csv.DictReader(io.StringIO(get("https://query.wikidata.org/sparql?" + urllib.parse.urlencode({"query": q}), "text/csv"))))
        json.dump({r["gn"].rsplit("/", 1)[1]: int(r["c"]) for r in rows}, open(f, "w"))
        print(name, len(rows), file=sys.stderr); time.sleep(2)
    counts[name] = json.load(open(f))
qids = sorted({q for d in counts.values() for q in d})
lf = f"{OUT}/labels.json"
labels = json.load(open(lf)) if os.path.exists(lf) else {}
todo = [q for q in qids if q not in labels]
for i in range(0, len(todo), 50):
    url = "https://www.wikidata.org/w/api.php?" + urllib.parse.urlencode({"action": "wbgetentities", "ids": "|".join(todo[i:i + 50]), "props": "labels|claims", "languages": "en|mul|es|de|fr|it|pt", "format": "json"})
    d = json.loads(get(url, "application/json"))
    for q, e in d.get("entities", {}).items():
        labels[q] = {"labels": {k: v["value"] for k, v in e.get("labels", {}).items()},
                     "types": sorted({c["mainsnak"].get("datavalue", {}).get("value", {}).get("id", "") for c in e.get("claims", {}).get("P31", [])} - {""})}
    if i % 1000 == 0:
        json.dump(labels, open(lf, "w")); print("labels", len(labels), file=sys.stderr)
    time.sleep(0.5)
json.dump({"counts": counts, "labels": labels}, open(OUT + "/wikidata_extra.json", "w"), ensure_ascii=False)
print("done", len(qids), file=sys.stderr)
