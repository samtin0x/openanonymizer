"""Python binding smoke test: prints one JSON line per text (must equal expected.jsonl) and checks the
redact_text() / analyze() / batch APIs against the JSON.

Usage: python bindings/python/tests/smoke.py TEXTS.json [KEY_FILE [surrogate | release MESSAGES.json]]   (with the
openanonymizer package installed). With KEY_FILE, placeholders are keyed by its bytes (must equal
expected_keyed.jsonl); with "surrogate" too, values are replaced by surrogates under that key (must equal
expected_surrogate.jsonl); with "release", surrogates again, but the lines are each text's release and mapping, the
manifest of the releases and the chat result of MESSAGES.json (must equal expected_release_surrogate.jsonl).
"""
import json
import sys

import openanonymizer


def main():
    with open(sys.argv[1], encoding="utf-8") as fh:
        texts = json.load(fh)
    key = None
    if len(sys.argv) > 2:
        with open(sys.argv[2], "rb") as fh:
            key = fh.read()
    mode = sys.argv[3] if len(sys.argv) > 3 else None
    replace = "surrogate" if mode in ("surrogate", "release") else None
    r = openanonymizer.Redactor(placeholder_key=key, replace=replace)
    if mode == "release":
        with open(sys.argv[4], encoding="utf-8") as fh:
            request = fh.read()
        releases = []
        for t in texts:
            release, mapping = r.redact_release(t)
            releases.append(release)
            sys.stdout.write(release + "\n" + mapping + "\n")
        sys.stdout.write(r.manifest(releases) + "\n" + r.redact_messages_json(request) + "\n")
        return
    for t in texts:
        js = r.redact_text_json(t)
        red, ms = r.redact_text(t)
        d = json.loads(js)
        assert red == d["text"], (red, d["text"])
        want = [(x["start"], x["end"], x["type"], x["value"], x["reason"]) for x in d["matches"]]
        assert [(m.start, m.end, m.type, m.value, m.reason) for m in ms] == want
        assert [(m.start, m.end, m.type, m.value, m.reason) for m in r.analyze(t)] == want
        sys.stdout.write(js + "\n")
    assert r.redact_batch_json(texts) == [r.redact_text_json(t) for t in texts]
    assert openanonymizer.__version__


if __name__ == "__main__":
    main()
