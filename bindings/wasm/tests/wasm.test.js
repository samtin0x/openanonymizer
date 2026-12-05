// node:test suite for the WASM package built for Node.js. Run from the repository root after
// `wasm-pack build bindings/wasm --release --target nodejs --out-dir pkg-node --out-name openanonymizer`:
//
//   node --test bindings/wasm/tests/*.test.js
//
// OPENANONYMIZER_WASM_PKG overrides the package directory. Every value is synthetic.
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { createHmac } = require("node:crypto");
const { readFileSync } = require("node:fs");
const { join, resolve } = require("node:path");
const { spawnSync } = require("node:child_process");

const PKG = resolve(process.env.OPENANONYMIZER_WASM_PKG || join(__dirname, "..", "pkg-node"));
const oa = require(join(PKG, "openanonymizer.js"));

const SMOKE = join(__dirname, "..", "..", "smoke");
const texts = JSON.parse(readFileSync(join(SMOKE, "texts.json"), "utf8"));
const expected = readFileSync(join(SMOKE, "expected.jsonl"), "utf8").split("\n").filter((l) => l !== "");
const DNI = "48213067F";

const r = new oa.Redactor();

test("exports and version", () => {
  for (const name of ["Redactor", "redactTextJson", "version"]) {
    assert.equal(typeof oa[name], "function", name);
  }
  const cargo = readFileSync(join(__dirname, "..", "..", "..", "Cargo.toml"), "utf8");
  const version = /^\[workspace\.package\][^[]*?^version = "([^"]+)"/m.exec(cargo)[1];
  assert.equal(oa.version(), version);
});

test("smoke texts give the cross-binding JSON byte for byte", () => {
  assert.equal(texts.length, expected.length);
  texts.forEach((t, i) => assert.equal(r.redactTextJson(t), expected[i], t));
});

test("the one-shot function equals an instance", () => {
  assert.equal(oa.redactTextJson(texts[0]), r.redactTextJson(texts[0]));
});

test("offsets are code points and UTF-8 bytes", () => {
  const s = `\u{1F600} café DNI ${DNI}`;
  const out = JSON.parse(r.redactTextJson(s));
  const [m] = out.matches;
  assert.equal(out.text, `\u{1F600} café DNI <ES_DNI_1>`);
  assert.equal(Array.from(s).slice(m.start, m.end).join(""), DNI);
  assert.equal(Buffer.from(s, "utf8").subarray(m.byte_start, m.byte_end).toString("utf8"), DNI);
});

test("texts without findings", () => {
  for (const s of ["", "abcd", "nothing to see here"]) {
    assert.deepEqual(JSON.parse(r.redactTextJson(s)), { text: s, matches: [], complete: true });
  }
});

test("a lone surrogate becomes U+FFFD in the UTF-8 conversion", () => {
  assert.equal(JSON.parse(r.redactTextJson("bad \ud800 x ana.example@example.org")).text, "bad � x <EMAIL_1>");
});

test("setToday fixes the date and keeps the other results", () => {
  const fixed = new oa.Redactor();
  assert.equal(fixed.setToday(2026, 1, 15), undefined);
  assert.equal(fixed.redactTextJson(`DNI ${DNI}`), r.redactTextJson(`DNI ${DNI}`));
  assert.equal(fixed.useClock(), undefined);
  assert.equal(fixed.redactTextJson(`DNI ${DNI}`), r.redactTextJson(`DNI ${DNI}`));
  fixed.free();
});

test("setToday takes only calendar dates", () => {
  const p = new oa.Redactor();
  for (const [y, m, d] of [[2026, 2, 29], [2026, 13, 1], [0, 1, 1], [2026, 4, 31]]) {
    assert.throws(() => p.setToday(y, m, d), (e) => e instanceof Error && /invalid date/.test(e.message));
  }
  assert.equal(p.setToday(2028, 2, 29), undefined);
  p.free();
});

// "today" is read from the JS clock on every call, not when the Redactor is made: a redactor made "yesterday"
// sees the date move when the clock does
test("an instance follows the JS clock", () => {
  const RealDate = Date;
  const at = (iso) => {
    globalThis.Date = class extends RealDate {
      constructor(...a) {
        super(...(a.length ? a : [iso]));
      }
    };
  };
  try {
    // a birth date in the future is not one; once the clock passes it, it is
    const text = "Date of birth: 15.01.2027";
    at("2026-01-15T12:00:00Z");
    const p = new oa.Redactor();
    assert.deepEqual(JSON.parse(p.redactTextJson(text)).matches, []);
    at("2027-06-01T12:00:00Z");
    const later = JSON.parse(p.redactTextJson(text)).matches.map((m) => m.type);
    assert.deepEqual(later, ["DATE_OF_BIRTH"], "the instance made before reads the moved clock");
    p.free();
  } finally {
    globalThis.Date = RealDate;
  }
});

test("warmUp is idempotent", () => {
  r.warmUp();
  r.warmUp();
  assert.equal(r.redactTextJson(texts[0]), expected[0]);
});

test("a chat request shares one mapping and joins split values", () => {
  const req = [
    { role: "user", content: "my DNI is 4821" },
    { role: "user", content: [{ type: "text", text: "3067F" }, { type: "image_url", image_url: { url: "x" } }] },
    { role: "assistant", content: "noted" },
  ];
  const out = JSON.parse(r.redactMessagesJson(JSON.stringify(req)));
  assert.equal(out.messages[0].content, "my DNI is <ES_DNI_1>");
  assert.deepEqual(out.messages[1].content, [
    { type: "text", text: "<ES_DNI_CONT_1>" },
    { type: "image_url", image_url: { url: "x" } },
  ]);
  assert.deepEqual(out.findings.map((f) => [f.message, f.part, f.placeholder]), [
    [0, null, "<ES_DNI_1>"],
    [1, 0, "<ES_DNI_CONT_1>"],
  ]);
  assert.equal(out.texts, 3);
});

test("a bad chat request throws an Error", () => {
  for (const bad of ["", "{}", "[1]"]) {
    assert.throws(() => r.redactMessagesJson(bad), (e) => e instanceof Error && e.message.startsWith("chat request: "));
  }
  assert.equal(r.redactTextJson(texts[0]), expected[0], "the instance stays usable");
});

// The binding has no runtime type check: wasm-bindgen's string conversion fails on a non-string (a TypeError, or a
// RuntimeError from the module itself, after which the instance must be discarded, see bindings/wasm/README.md).
// Run in a child process so a failed module cannot affect the other tests.
test("non-string input throws (pinned: no type check in the binding)", () => {
  const script = `
    const oa = require(${JSON.stringify(join(PKG, "openanonymizer.js"))});
    const out = [];
    for (const bad of [undefined, null, 1]) {
      try { new oa.Redactor().redactTextJson(bad); out.push("returned"); }
      catch (e) { out.push(e instanceof TypeError || e instanceof WebAssembly.RuntimeError ? "threw" : String(e)); }
    }
    process.stdout.write(JSON.stringify(out));
  `;
  const p = spawnSync(process.execPath, ["-e", script], { encoding: "utf8" });
  assert.equal(p.status, 0, p.stderr);
  assert.deepEqual(JSON.parse(p.stdout), ["threw", "threw", "threw"]);
});

test("an input over maxInputBytes throws an InputTooLargeError before any work", () => {
  assert.equal(r.maxInputBytes, 10 * 1024 * 1024);
  const small = new oa.Redactor();
  small.setMaxInputBytes(16);
  assert.equal(small.maxInputBytes, 16);
  const fits = `DNI ${DNI} é`; // 16 UTF-8 bytes
  assert.equal(JSON.parse(small.redactTextJson(fits)).matches[0].type, "ES_DNI");
  const tooLarge = { name: "InputTooLargeError", message: "input too large: 17 bytes, the limit is 16" };
  assert.throws(() => small.redactTextJson(fits + "!"), tooLarge);
  assert.throws(() => small.redactMessagesJson(JSON.stringify([{ role: "user", content: "x" }])), {
    name: "InputTooLargeError",
  });
  assert.equal(small.redactTextJson(fits), small.redactTextJson(fits), "the instance stays usable");
  small.free();
});

test("maxInputBytes must be a non-negative integer", () => {
  const p = new oa.Redactor();
  p.setMaxInputBytes(1000);
  for (const bad of [-1, Number.NaN, 1.5, Number.POSITIVE_INFINITY]) {
    assert.throws(() => p.setMaxInputBytes(bad), /maxInputBytes must be a non-negative integer/, String(bad));
    assert.equal(p.maxInputBytes, 1000, `unchanged after ${bad}`);
  }
  p.setMaxInputBytes(2 ** 32 + 5); // above the address space: no limit, not 5
  assert.equal(p.maxInputBytes, 2 ** 32 - 1);
  p.setMaxInputBytes(0);
  assert.equal(p.maxInputBytes, 0);
  p.free();
});

test("every limit policy is accepted and the JSON says the scan was complete", () => {
  const p = new oa.Redactor();
  for (const name of ["mask", "refuse", "report"]) {
    assert.equal(p.setLimitPolicy(name), undefined);
    assert.equal(JSON.parse(p.redactTextJson(`DNI ${DNI}`)).complete, true, name);
  }
  assert.throws(() => p.setLimitPolicy("ignore"), (e) => e instanceof Error && /limit policy/.test(e.message));
  p.free();
});

const KEY = "a synthetic placeholder key";
const tag = (type, value, digits = 12) =>
  `<${type}_${createHmac("sha256", KEY).update(`${type}\x1f${value}`).digest("hex").slice(0, digits)}>`;

test("setPlaceholderKey keys the placeholders, null numbers them again", () => {
  const k = new oa.Redactor();
  assert.equal(k.keyedPlaceholders, false);
  k.setPlaceholderKey(KEY);
  assert.equal(k.keyedPlaceholders, true);
  const out = JSON.parse(k.redactTextJson(`DNI ${DNI}, mail ana.example@example.org, again ${DNI}`));
  const [dni, email] = [tag("ES_DNI", DNI), tag("EMAIL", "ana.example@example.org")];
  assert.equal(out.text, `DNI ${dni}, mail ${email}, again ${dni}`);
  k.setPlaceholderLength(8);
  assert.equal(JSON.parse(k.redactTextJson(`DNI ${DNI}`)).text, `DNI ${tag("ES_DNI", DNI, 8)}`);
  k.setPlaceholderKey(new TextEncoder().encode(KEY));
  assert.equal(JSON.parse(k.redactTextJson(`DNI ${DNI}`)).text, `DNI ${tag("ES_DNI", DNI, 8)}`, "bytes = string");
  k.setPlaceholderKey(null);
  assert.equal(k.keyedPlaceholders, false);
  assert.equal(k.redactTextJson(`DNI ${DNI}`), r.redactTextJson(`DNI ${DNI}`));
});

test("chat redaction uses the keyed placeholders", () => {
  const k = new oa.Redactor();
  k.setPlaceholderKey(KEY);
  const request = JSON.stringify([{ role: "user", content: "mail ana.example@example.org" }]);
  const chat = JSON.parse(k.redactMessagesJson(request));
  const email = tag("EMAIL", "ana.example@example.org");
  assert.equal(chat.messages[0].content, `mail ${email}`);
  assert.deepEqual(chat.placeholders[email], { type: "EMAIL", value: "ana.example@example.org" });
});

test("smoke texts give the keyed cross-binding JSON byte for byte", () => {
  const want = readFileSync(join(SMOKE, "expected_keyed.jsonl"), "utf8").split("\n").filter((l) => l !== "");
  const k = new oa.Redactor();
  k.setPlaceholderKey(new Uint8Array(readFileSync(join(SMOKE, "placeholder.key"))));
  assert.deepEqual(texts.map((t) => k.redactTextJson(t)), want);
});

test("an empty or mistyped placeholder key and a length outside 8 to 16 throw and change nothing", () => {
  const k = new oa.Redactor();
  for (const key of ["", new Uint8Array(0), 42, {}]) {
    assert.throws(() => k.setPlaceholderKey(key), /placeholder key/);
  }
  for (const n of [0, 7, 8.5, 17, -12, NaN, Infinity]) {
    assert.throws(() => k.setPlaceholderLength(n), /placeholder length/);
  }
  assert.equal(k.keyedPlaceholders, false);
  assert.equal(k.redactTextJson(`DNI ${DNI}`), r.redactTextJson(`DNI ${DNI}`));
});

test("only fast mode runs in WebAssembly", () => {
  const p = new oa.Redactor();
  assert.equal(p.mode, "fast");
  assert.equal(p.setMode("fast"), undefined);
  assert.throws(() => p.setMode("full"), (e) => e instanceof Error && /judge model/.test(e.message));
  assert.throws(() => p.setMode("quick"), (e) => e instanceof Error && /invalid mode/.test(e.message));
  for (const [former, now] of [["precise", "fast"], ["strict", "full"], ["balanced", "full"]]) {
    const renamed = new RegExp(`mode '${former}' was renamed to '${now}'`);
    assert.throws(() => p.setMode(former), (e) => e instanceof Error && renamed.test(e.message));
  }
  assert.equal(p.mode, "fast");
});

test("the person finders are options", () => {
  const record = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
  const p = new oa.Redactor();
  const kinds = () => JSON.parse(p.redactTextJson(record)).matches.map((m) => m.type);
  assert.deepEqual(kinds(), ["PERSON"]);
  p.setQuasi(true);
  p.setSpecial(true);
  assert.deepEqual(kinds(), ["PERSON", "QUASI_AGE", "SPECIAL_HEALTH"]);
  p.setNames(false);
  assert.deepEqual(kinds(), ["QUASI_AGE", "SPECIAL_HEALTH"]);
  const company = "Talleres Pérez S.L. y Marta";
  const o = new oa.Redactor();
  const types = () => JSON.parse(o.redactTextJson(company)).matches.map((m) => m.type);
  // organisations are always found, whatever the categories
  assert.deepEqual(types(), ["ORGANIZATION"]);
  o.setNames(false);
  o.setQuasi(true);
  assert.deepEqual(types(), ["ORGANIZATION"]);
});

test("surrogates keep the layout and drop the value", () => {
  const s = new oa.Redactor();
  s.setPlaceholderKey("a synthetic surrogate key");
  s.setReplace("surrogate");
  assert.equal(s.replace, "surrogate");
  assert.equal(s.surrogateProfile, "invalid");
  const out = JSON.parse(s.redactTextJson(`DNI ${DNI}`));
  assert.equal(out.text, `DNI ${out.matches[0].replacement}`);
  assert.notEqual(out.matches[0].replacement, DNI);
  const keyed = readFileSync(join(SMOKE, "placeholder.key"));
  const smoke = new oa.Redactor();
  smoke.setPlaceholderKey(new Uint8Array(keyed));
  smoke.setReplace("surrogate");
  const want = readFileSync(join(SMOKE, "expected_surrogate.jsonl"), "utf8").split("\n").filter((l) => l !== "");
  texts.forEach((t, i) => assert.equal(smoke.redactTextJson(t), want[i], t));
  const short = new oa.Redactor();
  short.setPlaceholderKey("short");
  assert.throws(() => short.setReplace("surrogate"), /16 bytes/);
});

test("surrogates without a key draw from crypto.getRandomValues", () => {
  const s = new oa.Redactor();
  s.setReplace("surrogate");
  s.setSurrogateProfile("valid");
  assert.equal(s.surrogateProfile, "valid");
  const { release, mapping } = s.redactRelease(`DNI ${DNI}`);
  assert.ok(!release.includes(DNI) && mapping.includes(DNI));
  assert.equal(JSON.parse(s.manifest([release])).types.ES_DNI.count, 1);
  assert.throws(() => s.setReplace("fake"));
  assert.throws(() => s.setSurrogateProfile("loose"));
  for (const [former, now] of [["strict", "invalid"], ["utility", "valid"]]) {
    const renamed = new RegExp(`surrogate profile '${former}' was renamed to '${now}'`);
    assert.throws(() => s.setSurrogateProfile(former), (e) => e instanceof Error && renamed.test(e.message));
  }
  assert.equal(s.surrogateProfile, "valid", "a refused name leaves the profile unchanged");
  const plain = new oa.Redactor();
  assert.throws(() => plain.setReplace("keyed"), /placeholder key/);
});

test("surrogates fail closed without a random source", () => {
  const script = `
    Object.defineProperty(globalThis, "crypto", { value: undefined, configurable: true });
    const oa = require(${JSON.stringify(join(PKG, "openanonymizer.js"))});
    const r = new oa.Redactor();
    r.setReplace("surrogate");
    try { r.redactTextJson("DNI ${DNI}"); console.log("no error"); } catch (e) { console.log(e.name); }
    r.setPlaceholderKey("a synthetic surrogate key");
    console.log(JSON.parse(r.redactTextJson("DNI ${DNI}")).matches.length);
  `;
  const out = spawnSync(process.execPath, ["-e", script], { encoding: "utf8" });
  assert.equal(out.stdout.trim(), "NoRandomError\n1", out.stderr);
});
