#!/usr/bin/env node
// Publish the npm packages of a release, skipping any name@version that is already on the registry (re-runs
// after a partial failure resume instead of failing):
//
//   1. the napi-rs platform packages in <node-dir>/npm/* (prepared by `napi create-npm-dir` + `napi artifacts`),
//      each with the repository's LICENSE, THIRD_PARTY_NOTICES and COPYING.LESSER added
//   2. the main Node package <node-dir>, with optionalDependencies pointing at exactly those platform packages
//   3. the @openanonymizer/wasm tarball (built by `npm pack` in the build job)
//
// Every package is checked before anything is published: a package marked "private": true stops a real run
// before the first upload, so a release never ships platform packages without the package that loads them.
//
// Usage: node .github/scripts/npm-publish.mjs --node-dir bindings/node --wasm-tarball FILE.tgz --version X.Y.Z
//          [--root .] [--dry-run] [--provenance] [--tag latest]
// Authentication: npm trusted publishing (OIDC, npm >= 11.5.1), or a token in npm's config (the release workflow
// writes the NPM_TOKEN secret there with `npm config set` when it is set).
import { copyFileSync, existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { join, resolve } from "node:path";

const argv = process.argv.slice(2);
const flag = (f) => argv.includes(f);
const value = (f) => {
  const i = argv.indexOf(f);
  return i === -1 ? undefined : argv[i + 1];
};
const nodeDir = value("--node-dir");
const root = value("--root") ?? ".";
const wasmTarball = value("--wasm-tarball");
const version = value("--version");
const distTag = value("--tag") ?? "latest";
const dryRun = flag("--dry-run");
const provenance = flag("--provenance");
if (!nodeDir || !version) {
  console.error("usage: npm-publish.mjs --node-dir DIR --version X.Y.Z [--wasm-tarball FILE] [--dry-run] [--provenance] [--tag TAG]");
  process.exit(2);
}

const readJson = (p) => JSON.parse(readFileSync(p, "utf8"));
const writeJson = (p, v) => writeFileSync(p, JSON.stringify(v, null, 2) + "\n");

function alreadyPublished(name, ver) {
  const r = spawnSync("npm", ["view", `${name}@${ver}`, "version", "--json"], { encoding: "utf8" });
  return r.status === 0 && r.stdout.trim() !== "" && JSON.parse(r.stdout) === ver;
}

function publish(target, name, ver) {
  if (alreadyPublished(name, ver)) {
    console.log(`${name}@${ver}: already on the registry, skipping`);
    return;
  }
  const args = ["publish", target, "--access", "public", "--tag", distTag];
  if (provenance) args.push("--provenance");
  if (dryRun) args.push("--dry-run");
  console.log(`+ npm ${args.join(" ")}`);
  execFileSync("npm", args, { stdio: "inherit" });
}

function check(cond, msg) {
  if (!cond) {
    console.error(`::error::${msg}`);
    process.exit(1);
  }
}

// Validate everything first: nothing is uploaded unless every package can be published.
const npmDir = join(nodeDir, "npm");
check(existsSync(npmDir), `${npmDir} does not exist; run napi create-npm-dir and napi artifacts first`);
const platforms = readdirSync(npmDir).filter((d) => existsSync(join(npmDir, d, "package.json"))).sort();
check(platforms.length > 0, `no platform packages in ${npmDir}`);
const platformPkgs = platforms.map((dir) => {
  const pkgDir = resolve(npmDir, dir);
  const pkg = readJson(join(pkgDir, "package.json"));
  check(pkg.version === version, `${pkg.name}: version ${pkg.version}, expected ${version}`);
  check(!pkg.private, `${pkg.name} is "private": true`);
  for (const f of pkg.files ?? []) check(existsSync(join(pkgDir, f)), `${pkg.name}: ${f} is missing (build artefact not downloaded?)`);
  return { pkgDir, pkg };
});

const mainPath = join(nodeDir, "package.json");
const main = readJson(mainPath);
check(main.version === version, `${main.name}: version ${main.version}, expected ${version}`);

const wasmPkg = wasmTarball
  ? JSON.parse(execFileSync("tar", ["-xOzf", wasmTarball, "package/package.json"], { encoding: "utf8" }))
  : undefined;
if (wasmPkg) check(wasmPkg.version === version, `${wasmPkg.name}: version ${wasmPkg.version}, expected ${version}`);

const locked = [
  main.private && `${main.name} ("private": true in ${mainPath})`,
  wasmPkg?.private && `${wasmPkg.name} ("private": true, set by tools/set_wasm_package_name.js)`,
].filter(Boolean);
if (locked.length) {
  check(dryRun, `refusing to publish anything: ${locked.join(" and ")}; remove the lock to publish (docs/releasing.md)`);
  console.log(`::warning::locked against publishing: ${locked.join(", ")}; the dry run continues`);
}

const notices = ["LICENSE", "THIRD_PARTY_NOTICES", "COPYING.LESSER"];
for (const f of notices) check(existsSync(join(root, f)), `${join(root, f)} is missing (--root)`);

// 1. platform packages: npm always packs LICENSE, but the other notices only when `files` lists them
const optional = {};
for (const { pkgDir, pkg } of platformPkgs) {
  for (const f of notices) copyFileSync(join(root, f), join(pkgDir, f));
  pkg.files = [...new Set([...(pkg.files ?? []), ...notices])];
  writeJson(join(pkgDir, "package.json"), pkg);
  publish(pkgDir, pkg.name, pkg.version);
  optional[pkg.name] = pkg.version;
}

// 2. main package (its prepack script copies the notices from the repository root)
main.optionalDependencies = { ...(main.optionalDependencies ?? {}), ...optional };
writeJson(mainPath, main);
if (main.private) {
  console.log(`dry run: ${main.name} is private; packing it instead`);
  execFileSync("npm", ["pack", "--dry-run"], { stdio: "inherit", cwd: nodeDir });
} else {
  publish(resolve(nodeDir), main.name, main.version);
}

// 3. WASM package
if (wasmPkg) {
  if (wasmPkg.private) {
    console.log(`dry run: ${wasmPkg.name} is private; skipping it`);
  } else {
    publish(resolve(wasmTarball), wasmPkg.name, wasmPkg.version);
  }
}
console.log(dryRun ? "npm: dry run complete" : "npm: published");
