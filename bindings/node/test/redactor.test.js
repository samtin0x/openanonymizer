// node:test suite for the napi addon. Run from the repository root after copying a build to
// bindings/node/openanonymizer.node (see bindings/smoke/run_all.sh):
//
//   node --test bindings/node/test/*.test.js
//
// Every value is synthetic (computed check digits, example.org addresses).
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { createHmac } = require("node:crypto");
const { mkdtempSync, readFileSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");

const oa = require("..");

const SMOKE = join(__dirname, "..", "..", "smoke");
const texts = JSON.parse(readFileSync(join(SMOKE, "texts.json"), "utf8"));
const expected = readFileSync(join(SMOKE, "expected.jsonl"), "utf8").split("\n").filter((l) => l !== "");
const DNI = "48213067F";

const r = new oa.Redactor();

test("exports and version", () => {
  assert.deepEqual(Object.keys(oa).sort(), ["Redactor", "downloadModel", "version"]);
  const pkg = JSON.parse(readFileSync(join(__dirname, "..", "package.json"), "utf8"));
  assert.equal(oa.version(), pkg.version);
});

test("smoke texts give the cross-binding JSON byte for byte", () => {
  assert.equal(texts.length, expected.length);
  texts.forEach((t, i) => assert.equal(r.redactTextJson(t), expected[i], t));
});

test("redaction result", () => {
  const out = JSON.parse(r.redactTextJson(`Mi DNI es ${DNI}, mail ana.example@example.org`));
  assert.equal(out.text, "Mi DNI es <ES_DNI_1>, mail <EMAIL_1>");
  assert.deepEqual(
    out.matches.map((m) => [m.start, m.end, m.type, m.value, m.reason, m.placeholder]),
    [
      [10, 19, "ES_DNI", DNI, "checksum", "<ES_DNI_1>"],
      [26, 49, "EMAIL", "ana.example@example.org", "pattern", "<EMAIL_1>"],
    ]
  );
});

test("offsets are code points and UTF-8 bytes, not UTF-16 units", () => {
  const s = `\u{1F600} café DNI ${DNI}`;
  const [m] = JSON.parse(r.redactTextJson(s)).matches;
  // code points: Array.from splits a string by code point
  assert.equal(Array.from(s).slice(m.start, m.end).join(""), DNI);
  assert.equal(Buffer.from(s, "utf8").subarray(m.byte_start, m.byte_end).toString("utf8"), DNI);
  // a UTF-16 index would be one higher here (the emoji is two code units)
  assert.equal(s.indexOf(DNI), m.start + 1);
});

test("texts without findings", () => {
  for (const s of ["", "abcd", "nothing to see here"]) {
    assert.deepEqual(JSON.parse(r.redactTextJson(s)), { text: s, matches: [], complete: true });
  }
});

test("a lone surrogate becomes U+FFFD in the UTF-8 conversion", () => {
  const out = JSON.parse(r.redactTextJson("bad \ud800 x ana.example@example.org"));
  assert.equal(out.text, "bad � x <EMAIL_1>");
});

test("non-string input throws instead of crashing", () => {
  for (const bad of [1, undefined, null, {}, ["a"]]) {
    assert.throws(() => r.redactTextJson(bad), { code: "StringExpected" });
  }
  assert.throws(() => r.redactBatchJson("not an array"), { code: "InvalidArg" });
  assert.throws(() => r.redactBatchJson(["ok", 2]), { code: "StringExpected" });
});

test("a chat request shares one mapping and joins split values", () => {
  const req = [
    { role: "user", content: "my DNI is 4821" },
    { role: "assistant", content: "go on" },
    { role: "user", content: [{ type: "text", text: "3067F, mail ana.example@example.org" }] },
    { role: "assistant", content: "noted ana.example@example.org", name: "bot" },
  ];
  const out = JSON.parse(r.redactMessagesJson(JSON.stringify(req)));
  assert.deepEqual(out.messages, [
    { role: "user", content: "my DNI is <ES_DNI_1>" },
    { role: "assistant", content: "go on" },
    { role: "user", content: [{ type: "text", text: "<ES_DNI_CONT_1>, mail <EMAIL_1>" }] },
    { role: "assistant", content: "noted <EMAIL_1>", name: "bot" },
  ]);
  assert.deepEqual(
    out.findings.map((f) => [f.message, f.part, f.start, f.end, f.placeholder]),
    [
      [0, null, 10, 14, "<ES_DNI_1>"],
      [2, 0, 0, 5, "<ES_DNI_CONT_1>"],
      [2, 0, 12, 35, "<EMAIL_1>"],
      [3, null, 6, 29, "<EMAIL_1>"],
    ]
  );
  assert.deepEqual(out.placeholders["<ES_DNI_CONT_1>"], { type: "ES_DNI_CONT", value: DNI });
  assert.equal(out.texts, 4);
});

test("a bad chat request throws", () => {
  for (const bad of ["", "{}", "[1]", "[{"]) {
    assert.throws(() => r.redactMessagesJson(bad), { code: "InvalidArg" });
  }
  assert.throws(() => r.redactMessagesJson(1), { code: "StringExpected" });
});

test("batch equals one call per text", () => {
  const batch = [...texts, ...texts, "", "nothing"];
  assert.deepEqual(
    r.redactBatchJson(batch),
    batch.map((t) => r.redactTextJson(t))
  );
  assert.deepEqual(r.redactBatchJson([]), []);
});

test("instances are independent and warmUp is idempotent", () => {
  const a = new oa.Redactor();
  a.warmUp();
  a.warmUp();
  assert.equal(a.redactTextJson(texts[0]), r.redactTextJson(texts[0]));
});

test("an input over maxInputBytes throws ERR_INPUT_TOO_LARGE before any work", () => {
  assert.equal(r.maxInputBytes, 10 * 1024 * 1024);
  const small = new oa.Redactor({ maxInputBytes: 16 });
  assert.equal(small.maxInputBytes, 16);
  const fits = `DNI ${DNI} é`; // 16 UTF-8 bytes
  assert.equal(JSON.parse(small.redactTextJson(fits)).matches[0].type, "ES_DNI");
  const tooLarge = { code: "ERR_INPUT_TOO_LARGE", message: "input too large: 17 bytes, the limit is 16" };
  assert.throws(() => small.redactTextJson(fits + "!"), tooLarge);
  assert.throws(() => small.redactBatchJson([fits, fits + "!"]), { code: "ERR_INPUT_TOO_LARGE" });
  assert.throws(() => small.redactMessagesJson(JSON.stringify([{ role: "user", content: "x" }])), {
    code: "ERR_INPUT_TOO_LARGE",
  });
  for (const bad of [-1, 1.5, Number.NaN]) {
    assert.throws(() => new oa.Redactor({ maxInputBytes: bad }), { code: "InvalidArg" });
  }
});

test("every limit policy is accepted and the JSON says the scan was complete", () => {
  for (const limitPolicy of ["mask", "refuse", "report"]) {
    const p = new oa.Redactor({ limitPolicy });
    const out = JSON.parse(p.redactTextJson(`DNI ${DNI}`));
    assert.equal(out.complete, true, limitPolicy);
    assert.equal(JSON.parse(p.redactMessagesJson(JSON.stringify([{ role: "user", content: "hi there" }]))).complete, true);
  }
  assert.throws(() => new oa.Redactor({ limitPolicy: "ignore" }), { code: "InvalidArg" });
});

test("every names model is accepted and an unknown one is an InvalidArg", () => {
  const record = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
  for (const namesModel of ["auto", "always", "off"]) {
    // Fast mode never runs the name tagger, so each setting leaves the rules' names as they are
    const p = new oa.Redactor({ namesModel });
    assert.deepEqual(JSON.parse(p.redactTextJson(record)).matches.map((m) => m.type), ["PERSON"], namesModel);
  }
  for (const namesModel of ["sometimes", "Auto", ""]) {
    assert.throws(() => new oa.Redactor({ namesModel }), { code: "InvalidArg", message: /namesModel/ });
  }
  assert.throws(() => new oa.Redactor({ namesModel: 1 }));
});

const KEY = "a synthetic placeholder key";
const tag = (type, value, digits = 12) =>
  `<${type}_${createHmac("sha256", KEY).update(`${type}\x1f${value}`).digest("hex").slice(0, digits)}>`;

test("placeholders are numbered unless a placeholderKey is given", () => {
  assert.equal(r.keyedPlaceholders, false);
  const k = new oa.Redactor({ placeholderKey: KEY });
  assert.equal(k.keyedPlaceholders, true);
  const out = JSON.parse(k.redactTextJson(`DNI ${DNI}, mail ana.example@example.org, again ${DNI}`));
  const [dni, email] = [tag("ES_DNI", DNI), tag("EMAIL", "ana.example@example.org")];
  assert.equal(out.text, `DNI ${dni}, mail ${email}, again ${dni}`);
  assert.deepEqual(out.matches.map((m) => m.placeholder), [dni, email, dni]);
});

test("a keyed placeholder depends only on key, type and value", () => {
  const text = `DNI ${DNI}`;
  const fromString = new oa.Redactor({ placeholderKey: KEY }).redactTextJson(text);
  assert.equal(new oa.Redactor({ placeholderKey: Buffer.from(KEY) }).redactTextJson(text), fromString);
  assert.equal(new oa.Redactor({ placeholderKey: new TextEncoder().encode(KEY) }).redactTextJson(text), fromString);
  const short = new oa.Redactor({ placeholderKey: KEY, placeholderLength: 8 });
  assert.equal(JSON.parse(short.redactTextJson(text)).text, `DNI ${tag("ES_DNI", DNI, 8)}`);
  const chat = JSON.parse(
    new oa.Redactor({ placeholderKey: KEY }).redactMessagesJson(
      JSON.stringify([{ role: "user", content: "mail ana.example@example.org" }])
    )
  );
  const email = tag("EMAIL", "ana.example@example.org");
  assert.equal(chat.messages[0].content, `mail ${email}`);
  assert.deepEqual(chat.placeholders[email], { type: "EMAIL", value: "ana.example@example.org" });
});

test("smoke texts give the keyed cross-binding JSON byte for byte", () => {
  const key = readFileSync(join(SMOKE, "placeholder.key"));
  const want = readFileSync(join(SMOKE, "expected_keyed.jsonl"), "utf8").split("\n").filter((l) => l !== "");
  const k = new oa.Redactor({ placeholderKey: key });
  assert.deepEqual(texts.map((t) => k.redactTextJson(t)), want);
});

test("an empty placeholderKey or a placeholderLength outside 8 to 16 throws", () => {
  for (const placeholderKey of ["", new Uint8Array(0)]) {
    assert.throws(() => new oa.Redactor({ placeholderKey }), { code: "InvalidArg" });
  }
  for (const placeholderLength of [0, 7, 8.5, 17, -12, NaN, Infinity]) {
    assert.throws(() => new oa.Redactor({ placeholderKey: KEY, placeholderLength }), { code: "InvalidArg" });
  }
});

test("full mode needs its model", () => {
  assert.equal(r.mode, "fast");
  assert.equal(new oa.Redactor({ mode: "fast" }).mode, "fast");
  assert.throws(() => new oa.Redactor({ mode: "quick" }), { code: "InvalidArg" });
  for (const [former, now] of [["precise", "fast"], ["strict", "full"], ["balanced", "full"]]) {
    assert.throws(() => new oa.Redactor({ mode: former }), {
      code: "InvalidArg",
      message: new RegExp(`mode '${former}' was renamed to '${now}'`),
    });
  }
  assert.throws(() => new oa.Redactor({ mode: "full", judgeThreads: 0 }), { code: "InvalidArg" });
  const names = ["OPENANONYMIZER_JUDGE_DIR", "OPENANONYMIZER_CACHE_DIR", "OPENANONYMIZER_OFFLINE"];
  const saved = names.map((n) => process.env[n]);
  delete process.env.OPENANONYMIZER_JUDGE_DIR;
  // no published model in an empty cache, and no download
  const cache = mkdtempSync(join(tmpdir(), "openanonymizer-cache-"));
  process.env.OPENANONYMIZER_CACHE_DIR = cache;
  process.env.OPENANONYMIZER_OFFLINE = "1";
  try {
    for (const mode of ["full"]) {
      assert.throws(() => new oa.Redactor({ mode }), { code: "ERR_JUDGE_MODEL" });
      assert.throws(() => new oa.Redactor({ mode, judgeModel: "/nonexistent/judge/model" }), {
        code: "ERR_JUDGE_MODEL",
      });
    }
  } finally {
    names.forEach((n, i) => (saved[i] === undefined ? delete process.env[n] : (process.env[n] = saved[i])));
    rmSync(cache, { recursive: true, force: true });
  }
});

test("the person finders are options", () => {
  const record = "Patient: Laura Bennett\nAge: 46\nDiagnosis: hypertension";
  const kinds = (r) => JSON.parse(r.redactTextJson(record)).matches.map((m) => m.type);
  assert.deepEqual(kinds(new oa.Redactor()), ["PERSON"]);
  assert.deepEqual(kinds(new oa.Redactor({ quasi: true, special: true })), ["PERSON", "QUASI_AGE", "SPECIAL_HEALTH"]);
  assert.deepEqual(kinds(new oa.Redactor({ names: false })), []);
  const company = "Talleres Pérez S.L. y Marta";
  const types = (r) => JSON.parse(r.redactTextJson(company)).matches.map((m) => m.type);
  // organisations are always found, whatever the categories
  assert.deepEqual(types(new oa.Redactor()), ["ORGANIZATION"]);
  assert.deepEqual(types(new oa.Redactor({ names: false, quasi: true, special: true })), ["ORGANIZATION"]);
});

test("surrogates keep the layout and drop the value", () => {
  const s = new oa.Redactor({ replace: "surrogate", placeholderKey: "a synthetic surrogate key" });
  assert.equal(s.replace, "surrogate");
  assert.equal(s.surrogateProfile, "invalid");
  const out = JSON.parse(s.redactTextJson(`DNI ${DNI}`));
  assert.equal(out.surrogate_version, "v1");
  assert.equal(out.text, `DNI ${out.matches[0].replacement}`);
  assert.notEqual(out.matches[0].replacement, DNI);
  assert.equal(s.redactTextJson(`DNI ${DNI}`), JSON.stringify(out));
  assert.throws(() => new oa.Redactor({ replace: "surrogate", placeholderKey: "short" }), /16 bytes/);
});

test("surrogate release, mapping and manifest", () => {
  const s = new oa.Redactor({ replace: "surrogate", surrogateProfile: "valid" });
  const { release, mapping } = s.redactRelease(`DNI ${DNI}`);
  assert.ok(!release.includes(DNI) && mapping.includes(DNI));
  const manifest = JSON.parse(s.manifest([release]));
  assert.equal(manifest.types.ES_DNI.count, 1);
  assert.equal(manifest.options.surrogate_profile, "valid");
  assert.throws(() => s.manifest(["{}"]), { code: "InvalidArg" });
});

test("replace options are checked", () => {
  assert.equal(new oa.Redactor({ placeholderKey: "k" }).replace, "keyed");
  assert.throws(() => new oa.Redactor({ replace: "keyed" }), { code: "InvalidArg" });
  assert.throws(() => new oa.Redactor({ replace: "fake" }), { code: "InvalidArg" });
  assert.throws(() => new oa.Redactor({ surrogateProfile: "loose" }), { code: "InvalidArg" });
  for (const [former, now] of [["strict", "invalid"], ["utility", "valid"]]) {
    assert.throws(() => new oa.Redactor({ replace: "surrogate", surrogateProfile: former }), {
      code: "InvalidArg",
      message: new RegExp(`surrogate profile '${former}' was renamed to '${now}'`),
    });
  }
});
