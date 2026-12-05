// Finds Microsoft's ONNX Runtime library for the judge model of Full mode.
//
// The optional dependency onnxruntime-node (Microsoft's official package) ships the library for each platform
// under bin/napi-v*/<platform>/<arch>/: libonnxruntime.so.1 on Linux, libonnxruntime.<version>.dylib on macOS,
// onnxruntime.dll on Windows. The package is located with require.resolve, which does not load it, and only for
// Full mode: Fast mode never looks for it.
//
// A judge-mode Redactor gets its library from the first of:
//   1. the `onnxruntime` option;
//   2. the environment variable ORT_DYLIB_PATH (read by the engine);
//   3. the installed onnxruntime-node package (this file);
//   4. the model directory (libonnxruntime.so, libonnxruntime.dylib or onnxruntime.dll inside it; read by the engine).
// Without any of them the constructor throws an Error with code ERR_JUDGE_MODEL. Without a model directory (no
// judgeModel option and no OPENANONYMIZER_JUDGE_DIR) the model is the published one in the local cache, which holds
// no library: a missing library is then reported before anything is downloaded.
"use strict";

const { readdirSync, statSync } = require("fs");
const { dirname, join } = require("path");

const RUNTIME_ENV = "ORT_DYLIB_PATH";
const JUDGE_DIR_ENV = "OPENANONYMIZER_JUDGE_DIR";
const JUDGE_MODES = new Set(["full"]);

/** The file names of the ONNX Runtime library on `platform` (a `process.platform` value), versioned or not. */
function libraryPattern(platform = process.platform) {
  if (platform === "win32") return /^onnxruntime\.dll$/i;
  if (platform === "darwin") return /^libonnxruntime(\.\d+)*\.dylib$/;
  return /^libonnxruntime\.so(\.\d+)*$/;
}

/** The unversioned file name the engine looks for in the model directory. */
function plainName(platform = process.platform) {
  if (platform === "win32") return "onnxruntime.dll";
  if (platform === "darwin") return "libonnxruntime.dylib";
  return "libonnxruntime.so";
}

function isFile(path) {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

function list(dir) {
  try {
    return readdirSync(dir);
  } catch {
    return [];
  }
}

/**
 * The ONNX Runtime library in `dir`, or undefined. Of several names for it, the longest (the fully versioned file,
 * e.g. libonnxruntime.1.31.1.dylib rather than libonnxruntime.1.dylib) wins.
 */
function libraryIn(dir, platform = process.platform) {
  const pattern = libraryPattern(platform);
  const names = list(dir)
    .filter((n) => pattern.test(n) && isFile(join(dir, n)))
    .sort((a, b) => b.length - a.length || (a < b ? -1 : a > b ? 1 : 0));
  return names.length ? join(dir, names[0]) : undefined;
}

/**
 * The library of the installed onnxruntime-node package for `platform` and `arch`, or undefined. `resolve` finds
 * the package's package.json (default: require.resolve from this file); the package itself is not loaded.
 */
function packageLibrary({ resolve = require.resolve, platform = process.platform, arch = process.arch } = {}) {
  let manifest;
  try {
    manifest = resolve("onnxruntime-node/package.json");
  } catch {
    return undefined;
  }
  const bin = join(dirname(manifest), "bin");
  const napi = list(bin)
    .filter((d) => /^napi-v\d+$/.test(d))
    .sort((a, b) => Number(b.slice(6)) - Number(a.slice(6)));
  for (const d of napi) {
    const library = libraryIn(join(bin, d, platform, arch), platform);
    if (library) return library;
  }
  return undefined;
}

function missing(mode) {
  const e = new Error(
    `mode "${mode}" runs the judge model on Microsoft's ONNX Runtime, which was not found: install onnxruntime-node ` +
      "or set ORT_DYLIB_PATH to the ONNX Runtime library (libonnxruntime.so, libonnxruntime.dylib or onnxruntime.dll)"
  );
  e.code = "ERR_JUDGE_MODEL";
  return e;
}

/**
 * A redactor of the native class `Native` for `options`, with the ONNX Runtime library found as described above
 * when the mode is full and no `onnxruntime` option is given.
 */
function construct(Native, options) {
  const mode = options && options.mode;
  if (!JUDGE_MODES.has(mode) || options.onnxruntime !== undefined || process.env[RUNTIME_ENV]) {
    return new Native(options);
  }
  const library = module.exports.packageLibrary();
  if (library !== undefined) return new Native({ ...options, onnxruntime: library });
  const modelDir = options.judgeModel ?? process.env[JUDGE_DIR_ENV];
  if (!modelDir) {
    // the published model (cache or download) has no library next to it: check the other options (in fast
    // mode, which loads and downloads nothing), then report the missing library before anything is downloaded
    new Native({ ...options, mode: "fast" });
    throw missing(mode);
  }
  // the model is checked first, so a missing model is reported before a missing runtime
  const redactor = new Native(options);
  if (isFile(join(modelDir, plainName()))) return redactor;
  throw missing(mode);
}

module.exports = { construct, libraryIn, libraryPattern, packageLibrary, plainName };
