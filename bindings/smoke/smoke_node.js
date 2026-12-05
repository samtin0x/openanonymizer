// Node (napi-rs) smoke test: one JSON line per text; must equal expected.jsonl.
// Usage: node bindings/smoke/smoke_node.js TEXTS.json [KEY_FILE [surrogate | release MESSAGES.json]]
//        (after building bindings/node)
// With KEY_FILE, placeholders are keyed by its bytes (must equal expected_keyed.jsonl); with "surrogate" too,
// values are replaced by surrogates under that key (must equal expected_surrogate.jsonl); with "release", each
// text's release and mapping, the manifest and the chat result of MESSAGES.json (expected_release_surrogate.jsonl).
"use strict";
const fs = require("fs");
const path = require("path");
const { Redactor, version } = require(path.join(__dirname, "../node"));

const texts = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const options = process.argv[3] ? { placeholderKey: fs.readFileSync(process.argv[3]) } : {};
if (process.argv[4] === "surrogate" || process.argv[4] === "release") options.replace = "surrogate";
const r = new Redactor(options);
if (process.argv[4] === "release") {
  const releases = texts.map((t) => r.redactRelease(t));
  const lines = releases.flatMap(({ release, mapping }) => [release, mapping]);
  lines.push(r.manifest(releases.map((x) => x.release)));
  lines.push(r.redactMessagesJson(fs.readFileSync(process.argv[5], "utf8")));
  process.stdout.write(lines.join("\n") + "\n");
  process.exit(0);
}
const out = texts.map((t) => r.redactTextJson(t));
const batch = r.redactBatchJson(texts);
if (JSON.stringify(batch) !== JSON.stringify(out)) throw new Error("batch != single");
if (!version()) throw new Error("empty version");
process.stdout.write(out.join("\n") + "\n");
