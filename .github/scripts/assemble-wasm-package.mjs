#!/usr/bin/env node
// Merge the two wasm-pack outputs (--target web and --target nodejs) into one npm package, @openanonymizer/wasm:
//
//   web/   ES module that fetches the .wasm next to it (browsers, bundlers, Deno, workers)
//   node/  CommonJS module that reads the .wasm from disk (Node.js), and index.mjs, an ES module over it with the
//          web build's interface: the default export `init` and `initSync`, which resolve at once because the
//          CommonJS module is ready on load, and the same named exports
//
// Conditional exports pick the right one: Node resolves "node" (index.mjs for `import`, the CommonJS module for
// `require`), everything else "default". The documented `import init, { Redactor } ...; await init()` therefore
// works unchanged in browsers and in Node.js.
// The version, licence, description, repository and `private` flag come from the wasm-pack package.json files
// (Cargo.toml, as adjusted by tools/set_wasm_package_name.js when that script ran first).
//
// Usage: node .github/scripts/assemble-wasm-package.mjs PKG_WEB PKG_NODE OUT_DIR [--name NAME] [--version X.Y.Z]
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const opt = (flag, fallback) => {
  const i = args.indexOf(flag);
  if (i === -1) return fallback;
  const [value] = args.splice(i, 2).slice(1);
  if (!value) throw new Error(`${flag} needs a value`);
  return value;
};
const name = opt("--name", "@openanonymizer/wasm");
const versionOverride = opt("--version", undefined);
const [pkgWeb, pkgNode, out] = args;
if (!pkgWeb || !pkgNode || !out) {
  console.error("usage: assemble-wasm-package.mjs PKG_WEB PKG_NODE OUT_DIR [--name NAME] [--version X.Y.Z]");
  process.exit(2);
}

const readJson = (p) => JSON.parse(readFileSync(p, "utf8"));
const web = readJson(join(pkgWeb, "package.json"));
const node = readJson(join(pkgNode, "package.json"));
if (web.version !== node.version) throw new Error(`version mismatch: web ${web.version}, node ${node.version}`);
const version = versionOverride ?? web.version;
if (versionOverride && versionOverride !== web.version) {
  throw new Error(`--version ${versionOverride} differs from the Cargo version ${web.version}`);
}

const skip = new Set(["package.json", ".gitignore"]);
const topLevel = /^(README|LICEN[CS]E|COPYING|NOTICE|THIRD_PARTY_NOTICES)/i;
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

function copyTarget(src, dir, type) {
  const dest = join(out, dir);
  mkdirSync(dest, { recursive: true });
  for (const entry of readdirSync(src)) {
    if (skip.has(entry)) continue;
    if (topLevel.test(entry)) {
      if (!existsSync(join(out, entry))) cpSync(join(src, entry), join(out, entry));
      continue;
    }
    cpSync(join(src, entry), join(dest, entry), { recursive: true });
  }
  // Node decides ESM vs CommonJS per directory from the nearest package.json.
  writeFileSync(join(dest, "package.json"), JSON.stringify({ type }, null, 2) + "\n");
}
copyTarget(pkgWeb, "web", "module");
copyTarget(pkgNode, "node", "commonjs");

const entry = (pkg, dir) => {
  const main = pkg.module ?? pkg.main;
  const types = pkg.types ?? pkg.typings;
  if (!main || !types) throw new Error(`${dir}: wasm-pack package.json has no main/module or types`);
  return { types: `./${dir}/${types}`, default: `./${dir}/${main}` };
};
const webEntry = entry(web, "web");
const nodeEntry = entry(node, "node");
const nodeModuleEntry = writeNodeModule(nodeEntry);
const wasmFiles = readdirSync(join(out, "web")).filter((f) => f.endsWith(".wasm"));

// The ES module entry for Node.js: the CommonJS build's exports under the web build's interface.
function writeNodeModule(cjs) {
  const main = cjs.default.replace(/^\.\/node\//, "./");
  const names = Object.keys(createRequire(import.meta.url)(resolve(out, cjs.default)));
  for (const name of names) {
    if (!/^[A-Za-z_$][\w$]*$/.test(name) || name === "default" || name === "initSync") {
      throw new Error(`${cjs.default}: cannot re-export ${JSON.stringify(name)} from an ES module`);
    }
  }
  const source = [
    "// ES module entry for Node.js with the interface of the web build. The CommonJS module below reads and",
    "// instantiates the .wasm when it loads, so init() and initSync() have nothing left to do but return it.",
    'import { createRequire } from "node:module";',
    "",
    `const wasm = createRequire(import.meta.url)(${JSON.stringify(main)});`,
    "",
    `export const { ${names.join(", ")} } = wasm;`,
    "",
    "export function initSync() {",
    "  return wasm;",
    "}",
    "",
    "export default async function init() {",
    "  return wasm;",
    "}",
    "",
  ].join("\n");
  const types = [
    `export * from ${JSON.stringify(main)};`,
    "",
    "/** Returns the module; it is ready on load in Node.js. Takes, and ignores, the web build's arguments. */",
    `export function initSync(module?: unknown): typeof import(${JSON.stringify(main)});`,
    "",
    "/** Resolves to the module; it is ready on load in Node.js. Takes, and ignores, the web build's arguments. */",
    `export default function init(module_or_path?: unknown): Promise<typeof import(${JSON.stringify(main)})>;`,
    "",
  ].join("\n");
  writeFileSync(join(out, "node", "index.mjs"), source);
  writeFileSync(join(out, "node", "index.d.mts"), types);
  return { types: "./node/index.d.mts", default: "./node/index.mjs" };
}

const exportsMap = {
  ".": { node: { import: nodeModuleEntry, require: nodeEntry }, default: webEntry },
  "./web": webEntry,
  "./node": { import: nodeModuleEntry, require: nodeEntry },
  ...Object.fromEntries(wasmFiles.map((f) => [`./${f}`, `./web/${f}`])),
  "./package.json": "./package.json",
};

const pkg = {
  name,
  version,
  description: web.description,
  license: web.license,
  repository: web.repository && { ...web.repository, directory: "bindings/wasm" },
  homepage: web.homepage,
  keywords: web.keywords,
  main: nodeEntry.default,
  module: webEntry.default,
  types: webEntry.types,
  exports: exportsMap,
  files: ["web/", "node/", ...readdirSync(out).filter((f) => topLevel.test(f))],
  sideEffects: ["./web/snippets/*", "./node/snippets/*"],
  publishConfig: { access: "public" },
  // Carried over from tools/set_wasm_package_name.js: the package stays unpublishable while it is marked private.
  private: web.private === true || node.private === true ? true : undefined,
};
for (const k of Object.keys(pkg)) if (pkg[k] === undefined) delete pkg[k];
writeFileSync(join(out, "package.json"), JSON.stringify(pkg, null, 2) + "\n");
console.log(`assembled ${name}@${version} in ${out} (web: ${webEntry.default}, node: ${nodeEntry.default})`);
