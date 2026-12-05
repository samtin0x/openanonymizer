// node:test suite for the assembled npm package @openanonymizer/wasm: the documented quick start must work from
// Node.js through the package's conditional exports, with `import` and with `require`. Run from the repository
// root after both wasm-pack builds (pkg-web and pkg-node, as bindings/smoke/run_all.sh makes them):
//
//   node --test bindings/wasm/tests/*.test.js
//
// Every value is synthetic.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { mkdtempSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { spawnSync } = require("node:child_process");

const ROOT = join(__dirname, "..", "..", "..");
const EXPECTED = "Write to <EMAIL_1>";

const work = mkdtempSync(join(tmpdir(), "openanonymizer-wasm-package-"));
test.after(() => rmSync(work, { recursive: true, force: true }));

const assembled = spawnSync(
  process.execPath,
  [
    join(ROOT, ".github", "scripts", "assemble-wasm-package.mjs"),
    join(ROOT, "bindings", "wasm", "pkg-web"),
    join(ROOT, "bindings", "wasm", "pkg-node"),
    join(work, "node_modules", "@openanonymizer", "wasm"),
  ],
  { encoding: "utf8" },
);

function run(args) {
  const out = spawnSync(process.execPath, args, { cwd: work, encoding: "utf8" });
  assert.equal(out.status, 0, out.stderr);
  return out.stdout.trim();
}

test("the package assembles from the two wasm-pack builds", () => {
  assert.equal(assembled.status, 0, assembled.stderr);
});

test("the README quick start runs in Node.js as an ES module", () => {
  const code = [
    'import init, { Redactor } from "@openanonymizer/wasm";',
    "await init();",
    "const r = new Redactor();",
    'console.log(JSON.parse(r.redactTextJson("Write to ana.example@example.org")).text);',
  ].join("\n");
  assert.equal(run(["--input-type=module", "-e", code]), EXPECTED);
});

test("initSync is available to ES modules in Node.js", () => {
  const code = [
    'import { initSync, redactTextJson } from "@openanonymizer/wasm";',
    "initSync();",
    'console.log(JSON.parse(redactTextJson("Write to ana.example@example.org")).text);',
  ].join("\n");
  assert.equal(run(["--input-type=module", "-e", code]), EXPECTED);
});

test("require loads the CommonJS build, ready without init", () => {
  const code = [
    'const { Redactor } = require("@openanonymizer/wasm");',
    'console.log(JSON.parse(new Redactor().redactTextJson("Write to ana.example@example.org")).text);',
  ].join("\n");
  assert.equal(run(["-e", code]), EXPECTED);
});
