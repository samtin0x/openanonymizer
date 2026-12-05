// Loads the native addon, trying in order for each platform name (e.g. linux-x64-gnu, darwin-arm64):
//   1. a build next to this file: openanonymizer.<platform>.node from `napi build --platform`, or
//      openanonymizer.node, a local build copied here (bindings/smoke/run_all.sh does that);
//   2. the npm platform package openanonymizer-<platform>, installed through optionalDependencies.
// A Redactor in full mode also gets Microsoft's ONNX Runtime library (runtime.js): the `onnxruntime` option,
// else ORT_DYLIB_PATH, else the optional dependency onnxruntime-node, else the model directory.
"use strict";

const { existsSync } = require("fs");
const { join } = require("path");
const runtime = require("./runtime.js");

function platforms() {
  const { platform, arch } = process;
  if (platform === "linux") {
    const glibc = process.report && process.report.getReport().header.glibcVersionRuntime;
    return [`linux-${arch}-${glibc ? "gnu" : "musl"}`];
  }
  if (platform === "win32") return [`win32-${arch}-msvc`];
  if (platform === "darwin") return [`darwin-${arch}`, "darwin-universal"];
  return [`${platform}-${arch}`];
}

function load() {
  const tried = [];
  for (const file of [...platforms().map((p) => `openanonymizer.${p}.node`), "openanonymizer.node"]) {
    const path = join(__dirname, file);
    tried.push(path);
    if (existsSync(path)) return require(path);
  }
  for (const pkg of platforms().map((p) => `openanonymizer-${p}`)) {
    tried.push(pkg);
    try {
      return require(pkg);
    } catch (e) {
      if (e.code !== "MODULE_NOT_FOUND") throw e;
    }
  }
  throw new Error(
    `openanonymizer: no native build for ${process.platform}-${process.arch} (looked for ${tried.join(", ")})`
  );
}

const native = load();

// `new Redactor(options)` builds the native class, with the runtime library of Full mode found first; the
// prototype, `instanceof` and the class's own properties stay the native class's.
const Redactor = new Proxy(native.Redactor, {
  construct(Native, args) {
    return runtime.construct(Native, args[0]);
  },
});

module.exports = { ...native, Redactor };
