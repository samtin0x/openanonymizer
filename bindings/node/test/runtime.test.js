// node:test suite for how a Full-mode Redactor finds Microsoft's ONNX Runtime library (runtime.js), with
// fake package and model directories: nothing here loads a model or a runtime library. The constructor tests need
// the addon at bindings/node/openanonymizer.node, as redactor.test.js does.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");

const runtime = require("../runtime.js");
const oa = require("..");

const LINUX = ["libonnxruntime.so.1", "libonnxruntime_providers_shared.so", "onnxruntime_binding.node"];
const MACOS = ["libonnxruntime.1.31.1.dylib", "libonnxruntime.1.dylib", "onnxruntime_binding.node"];
const WINDOWS = ["onnxruntime.dll", "DirectML.dll", "dxcompiler.dll", "onnxruntime_binding.node"];

function touch(dir, names) {
  mkdirSync(dir, { recursive: true });
  for (const n of names) writeFileSync(join(dir, n), "");
  return dir;
}

function scratch(t) {
  // real path: require.resolve resolves symbolic links (macOS /var is one)
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "openanonymizer-runtime-")));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** A fake onnxruntime-node package under `root` and a resolve() that finds it. */
function fakePackage(root, platform, arch, names, napi = "napi-v6") {
  const pkg = join(root, "node_modules", "onnxruntime-node");
  touch(pkg, []);
  writeFileSync(join(pkg, "package.json"), '{"name": "onnxruntime-node"}');
  touch(join(pkg, "bin", napi, platform, arch), names);
  return { pkg, resolve: (id) => require.resolve(id, { paths: [root] }) };
}

/** Runs `f` with the environment variables `vars` set (undefined: unset), then restores them. */
function withEnv(vars, f) {
  const saved = Object.fromEntries(Object.keys(vars).map((k) => [k, process.env[k]]));
  const set = (k, v) => (v === undefined ? delete process.env[k] : (process.env[k] = v));
  try {
    for (const [k, v] of Object.entries(vars)) set(k, v);
    return f();
  } finally {
    for (const [k, v] of Object.entries(saved)) set(k, v);
  }
}

/** Runs `f` with runtime.packageLibrary replaced by `found`. */
function withPackage(found, f) {
  const saved = runtime.packageLibrary;
  runtime.packageLibrary = found;
  try {
    return f();
  } finally {
    runtime.packageLibrary = saved;
  }
}

const NO_ENV = { ORT_DYLIB_PATH: undefined, OPENANONYMIZER_JUDGE_DIR: undefined };

test("the library of a directory, per platform", (t) => {
  const dir = scratch(t);
  const cases = [
    ["linux", LINUX, "libonnxruntime.so.1"],
    ["linux", ["libonnxruntime.so.1", "libonnxruntime.so.1.31.1"], "libonnxruntime.so.1.31.1"],
    ["darwin", MACOS, "libonnxruntime.1.31.1.dylib"],
    ["win32", WINDOWS, "onnxruntime.dll"],
    ["linux", ["libonnxruntime_providers_shared.so"], undefined],
    ["darwin", ["libonnxruntime_providers_shared.dylib"], undefined],
  ];
  cases.forEach(([platform, names, want], i) => {
    const found = runtime.libraryIn(touch(join(dir, String(i)), names), platform);
    assert.equal(found, want && join(dir, String(i), want), `${platform} ${names}`);
  });
  assert.equal(runtime.libraryIn(join(dir, "missing")), undefined);
});

test("the package library is found for the platform and arch", (t) => {
  const root = scratch(t);
  const { pkg, resolve } = fakePackage(root, "linux", "arm64", LINUX);
  touch(join(pkg, "bin", "napi-v6", "darwin", "arm64"), MACOS);
  assert.equal(
    runtime.packageLibrary({ resolve, platform: "linux", arch: "arm64" }),
    join(pkg, "bin", "napi-v6", "linux", "arm64", "libonnxruntime.so.1")
  );
  assert.equal(
    runtime.packageLibrary({ resolve, platform: "darwin", arch: "arm64" }),
    join(pkg, "bin", "napi-v6", "darwin", "arm64", "libonnxruntime.1.31.1.dylib")
  );
  assert.equal(runtime.packageLibrary({ resolve, platform: "linux", arch: "x64" }), undefined, "another arch");
  touch(join(pkg, "bin", "napi-v9", "linux", "arm64"), ["libonnxruntime.so.1"]);
  assert.match(runtime.packageLibrary({ resolve, platform: "linux", arch: "arm64" }), /napi-v9/, "the newest napi");
});

test("no package, no library", (t) => {
  const root = scratch(t);
  const resolve = (id) => require.resolve(id, { paths: [root] });
  assert.equal(runtime.packageLibrary({ resolve }), undefined);
});

test("without a runtime a judge mode fails when built", (t) => {
  const model = touch(join(scratch(t), "model"), ["tokenizer.json", "model_int8.onnx"]);
  withEnv(NO_ENV, () =>
    withPackage(
      () => undefined,
      () => {
        for (const mode of ["full"]) {
          assert.throws(() => new oa.Redactor({ mode, judgeModel: model }), {
            code: "ERR_JUDGE_MODEL",
            message: /install onnxruntime-node or set ORT_DYLIB_PATH/,
          });
        }
        // a missing model is reported first
        assert.throws(() => new oa.Redactor({ mode: "full", judgeModel: join(model, "missing") }), {
          code: "ERR_JUDGE_MODEL",
          message: /no judge model/,
        });
        // the library in the model directory is left to the engine
        touch(model, [runtime.plainName()]);
        assert.equal(new oa.Redactor({ mode: "full", judgeModel: model }).mode, "full");
      }
    )
  );
});

test("a judge mode builds with a runtime", (t) => {
  const root = scratch(t);
  const model = touch(join(root, "model"), ["tokenizer.json", "model_int8.onnx"]);
  const fake = join(root, "libonnxruntime.so.1");
  const searched = [];
  withEnv(NO_ENV, () =>
    withPackage(
      () => (searched.push(1), fake),
      () => {
        const r = new oa.Redactor({ mode: "full", judgeModel: model });
        assert.equal(r.mode, "full");
        assert.ok(r instanceof oa.Redactor);
        assert.equal(searched.length, 1);
        new oa.Redactor({ mode: "full", judgeModel: model, onnxruntime: "/opt/onnxruntime/libonnxruntime.so" });
        assert.equal(searched.length, 1, "an explicit library skips the search");
        withEnv({ ORT_DYLIB_PATH: "/opt/onnxruntime/libonnxruntime.so" }, () => {
          new oa.Redactor({ mode: "full", judgeModel: model });
        });
        assert.equal(searched.length, 1, "ORT_DYLIB_PATH skips the search");
      }
    )
  );
});

test("fast mode never looks for the runtime", () => {
  withPackage(
    () => assert.fail("Fast mode looked for ONNX Runtime"),
    () => {
      const { text } = JSON.parse(new oa.Redactor().redactTextJson("Write to ana.example@example.org"));
      assert.equal(text, "Write to <EMAIL_1>");
      assert.equal(new oa.Redactor({ mode: "fast", onnxruntime: "/nonexistent" }).mode, "fast");
    }
  );
});
