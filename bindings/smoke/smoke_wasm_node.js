// WASM (nodejs target) smoke test: one JSON line per text; must equal expected.jsonl.
// Usage: node bindings/smoke/smoke_wasm_node.js TEXTS.json [KEY_FILE [surrogate | release MESSAGES.json]]
//        (after wasm-pack build --target nodejs --out-dir pkg-node)
// With KEY_FILE, placeholders are keyed by its bytes (must equal expected_keyed.jsonl); with "surrogate" after it,
// values are replaced by surrogates under that key (must equal expected_surrogate.jsonl); with "release", each
// text's release and mapping, the manifest and the chat result of MESSAGES.json (expected_release_surrogate.jsonl).
"use strict";
const fs = require("fs");
const path = require("path");
const pkg = require(path.join(__dirname, "../wasm/pkg-node/openanonymizer.js"));

const texts = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const r = new pkg.Redactor();
if (process.argv[3]) r.setPlaceholderKey(new Uint8Array(fs.readFileSync(process.argv[3])));
if (process.argv[4] === "surrogate" || process.argv[4] === "release") r.setReplace("surrogate");
if (process.argv[4] === "release") {
  const releases = texts.map((t) => r.redactRelease(t));
  const lines = releases.flatMap(({ release, mapping }) => [release, mapping]);
  lines.push(r.manifest(releases.map((x) => x.release)));
  lines.push(r.redactMessagesJson(fs.readFileSync(process.argv[5], "utf8")));
  process.stdout.write(lines.join("\n") + "\n");
  process.exit(0);
}
const t0 = Date.now();
const out = texts.map((t) => r.redactTextJson(t));
process.stderr.write(`wasm: ${texts.length} texts in ${Date.now() - t0} ms (incl. lazy pattern compile)\n`);
if (!pkg.version()) throw new Error("empty version");
process.stdout.write(out.join("\n") + "\n");
