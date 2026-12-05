// node:test suite for the published model in the cache: downloadModel(), the ERR_MODEL_DOWNLOAD code and where
// a Full-mode Redactor finds its model. A local HTTP server stands in for Hugging Face
// (OPENANONYMIZER_MODEL_BASE_URL); its files are not the model, so every download here fails its SHA-256 check.
// Nothing here loads a model or a runtime library. Needs the addon at bindings/node/openanonymizer.node.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const http = require("node:http");
const { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");

const runtime = require("../runtime.js");
const oa = require("..");

// the revision of the published model (crates/openanonymizer-model/src/published.rs)
const REVISION = "0660a2bba0fadc8e161172f899d329326098f0be";

const VARS = [
  "OPENANONYMIZER_JUDGE_DIR",
  "OPENANONYMIZER_CACHE_DIR",
  "OPENANONYMIZER_OFFLINE",
  "HF_HUB_OFFLINE",
  "OPENANONYMIZER_MODEL_BASE_URL",
  "ORT_DYLIB_PATH",
];

/** A scratch cache root, a fake hub that records the paths asked for, and a clean environment for one test. */
async function setup(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "openanonymizer-download-")));
  const saved = Object.fromEntries(VARS.map((k) => [k, process.env[k]]));
  const paths = [];
  const server = http.createServer((req, res) => {
    paths.push(req.url);
    res.end("not the judge model");
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  for (const k of VARS) delete process.env[k];
  process.env.OPENANONYMIZER_CACHE_DIR = join(dir, "cache");
  process.env.OPENANONYMIZER_MODEL_BASE_URL = `http://127.0.0.1:${server.address().port}`;
  const savedPackage = runtime.packageLibrary;
  // a fake ONNX Runtime library, never loaded here
  runtime.packageLibrary = () => join(dir, "libonnxruntime.so");
  t.after(() => {
    runtime.packageLibrary = savedPackage;
    for (const [k, v] of Object.entries(saved)) v === undefined ? delete process.env[k] : (process.env[k] = v);
    server.close();
    rmSync(dir, { recursive: true, force: true });
  });
  return { dir, paths };
}


test("a file that fails its check is deleted and reported", async (t) => {
  const { dir, paths } = await setup(t);
  await assert.rejects(oa.downloadModel(), {
    code: "ERR_MODEL_DOWNLOAD",
    message: /model_int8\.onnx does not match the published model/,
  });
  assert.deepEqual(paths, [`/openanonymizer/openanonymizer-model/resolve/${REVISION}/model_int8.onnx`]);
  assert.deepEqual(readdirSync(join(dir, "cache", "judge", REVISION)), [".lock"], "no file or partial file is kept");
});

test("the cache directory can be given", async (t) => {
  const { dir } = await setup(t);
  await assert.rejects(oa.downloadModel(join(dir, "elsewhere")), { code: "ERR_MODEL_DOWNLOAD" });
  assert.ok(existsSync(join(dir, "elsewhere", "judge", REVISION)));
  assert.ok(!existsSync(join(dir, "cache")));
});

test("offline, the cache alone is used", async (t) => {
  const { paths } = await setup(t);
  for (const name of ["OPENANONYMIZER_OFFLINE", "HF_HUB_OFFLINE"]) {
    process.env[name] = "1";
    await assert.rejects(oa.downloadModel(), { code: "ERR_JUDGE_MODEL", message: /downloading is off/ });
    assert.throws(() => new oa.Redactor({ mode: "full" }), { code: "ERR_JUDGE_MODEL", message: /not in the cache/ });
    delete process.env[name];
  }
  assert.deepEqual(paths, [], "nothing is requested offline");
});

test("a judge mode downloads the published model", async (t) => {
  await setup(t);
  // the constructor blocks this thread, so this hub cannot answer: an unreachable one fails the same way
  process.env.OPENANONYMIZER_MODEL_BASE_URL = "http://127.0.0.1:9";
  for (const mode of ["full"]) {
    assert.throws(() => new oa.Redactor({ mode }), { code: "ERR_MODEL_DOWNLOAD", message: /model download failed/ });
  }
});

test("a given model directory comes before the cache", async (t) => {
  const { dir, paths } = await setup(t);
  const model = join(dir, "model");
  mkdirSync(model);
  for (const n of ["tokenizer.json", "model_int8.onnx"]) writeFileSync(join(model, n), "");
  assert.equal(new oa.Redactor({ mode: "full", judgeModel: model }).mode, "full");
  process.env.OPENANONYMIZER_JUDGE_DIR = model;
  assert.equal(new oa.Redactor({ mode: "full" }).mode, "full");
  process.env.OPENANONYMIZER_JUDGE_DIR = join(dir, "missing");
  assert.throws(() => new oa.Redactor({ mode: "full" }), { code: "ERR_JUDGE_MODEL", message: /does not exist/ });
  assert.deepEqual(paths, [], "the cache is not consulted");
});

test("a missing runtime is reported before any download", async (t) => {
  const { paths } = await setup(t);
  runtime.packageLibrary = () => undefined;
  assert.throws(() => new oa.Redactor({ mode: "full" }), {
    code: "ERR_JUDGE_MODEL",
    message: /install onnxruntime-node or set ORT_DYLIB_PATH/,
  });
  assert.deepEqual(paths, []);
});

test("fast mode never touches the cache", async (t) => {
  const { dir, paths } = await setup(t);
  assert.equal(new oa.Redactor().mode, "fast");
  assert.deepEqual(paths, []);
  assert.ok(!existsSync(join(dir, "cache")));
});
