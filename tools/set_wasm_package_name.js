#!/usr/bin/env node
// Set the npm metadata of wasm-pack output directories: name @openanonymizer/wasm, the licence, the repository
// fields and the LICENSE, THIRD_PARTY_NOTICES and COPYING.LESSER files, which wasm-pack does not copy. wasm-pack
// names a package after its crate (openanonymizer-wasm).
//
// Usage: node tools/set_wasm_package_name.js DIR [DIR...]   (e.g. bindings/wasm/pkg-web bindings/wasm/pkg-node)
"use strict";

const fs = require("fs");
const path = require("path");

const dirs = process.argv.slice(2);
if (dirs.length === 0) {
  console.error("usage: node tools/set_wasm_package_name.js DIR [DIR...]");
  process.exit(2);
}
for (const dir of dirs) {
  const file = path.join(dir, "package.json");
  if (!fs.existsSync(file)) {
    console.error(`${file}: not found (run wasm-pack build first)`);
    process.exit(1);
  }
  const pkg = JSON.parse(fs.readFileSync(file, "utf8"));
  pkg.name = "@openanonymizer/wasm";
  pkg.license = "(BUSL-1.1 AND LGPL-2.1-or-later)"; // the engine links the LGPL parts of openanonymizer-stdnum
  pkg.repository = {
    type: "git",
    url: "git+https://github.com/samtin0x/openanonymizer.git",
    directory: "bindings/wasm",
  };
  if (Array.isArray(pkg.files)) {
    for (const f of ["LICENSE", "THIRD_PARTY_NOTICES", "COPYING.LESSER"]) if (!pkg.files.includes(f)) pkg.files.push(f);
  }
  fs.writeFileSync(file, JSON.stringify(pkg, null, 2) + "\n");
  for (const f of ["LICENSE", "THIRD_PARTY_NOTICES", "COPYING.LESSER"]) {
    fs.copyFileSync(path.join(__dirname, "..", f), path.join(dir, f));
  }
  console.log(`${file}: ${pkg.name}@${pkg.version}`);
}
