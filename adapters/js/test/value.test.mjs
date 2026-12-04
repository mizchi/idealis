import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  asBool,
  asBytes,
  asInt,
  asString,
  canonicalize,
  encodeCanonical,
  fromNative,
  InvalidValue,
  toNative,
  vbool,
  vbytes,
  vint,
  vlist,
  vmap,
  vmodel,
  vnull,
  vrecord,
  vset,
  vstring,
} from "../src/index.js";

const fixture = JSON.parse(
  readFileSync(
    new URL("../../../fixtures/portable-values.json", import.meta.url),
    "utf8",
  ),
);

test("shared fixture: valid values encode to the canonical bytes", () => {
  for (const c of fixture.valid) {
    assert.equal(encodeCanonical(c.input), c.canonical, c.name);
  }
});

test("shared fixture: invalid values are rejected", () => {
  for (const c of fixture.invalid) {
    const input = "input" in c ? c.input : JSON.parse(c.json);
    assert.throws(() => canonicalize(input), InvalidValue, c.name);
  }
});

test("constructors build canonical values", () => {
  assert.deepEqual(vnull(), { type: "null" });
  assert.deepEqual(vbool(true), { type: "bool", value: true });
  assert.deepEqual(vint(42), { type: "int", value: "42" });
  assert.deepEqual(vint(-7n), { type: "int", value: "-7" });
  assert.deepEqual(vint("9007199254740993123"), {
    type: "int",
    value: "9007199254740993123",
  });
  assert.deepEqual(vstring("x"), { type: "string", value: "x" });
  assert.deepEqual(vbytes(new Uint8Array([0, 255])), {
    type: "bytes",
    value: "00ff",
  });
  assert.deepEqual(vmodel("alice"), { type: "model-value", value: "alice" });
  assert.equal(
    JSON.stringify(vrecord({ b: vint(1), a: vnull() })),
    '{"type":"record","value":[["a",{"type":"null"}],["b",{"type":"int","value":"1"}]]}',
  );
  assert.equal(
    JSON.stringify(vset([vint(2), vint(1), vint(2)])),
    '{"type":"set","value":[{"type":"int","value":"1"},{"type":"int","value":"2"}]}',
  );
  assert.equal(
    JSON.stringify(
      vmap([
        [vstring("b"), vnull()],
        [vint(1), vnull()],
      ]),
    ),
    '{"type":"map","value":[[{"type":"int","value":"1"},{"type":"null"}],[{"type":"string","value":"b"},{"type":"null"}]]}',
  );
  assert.equal(vlist([vint(2), vint(1)]).value.length, 2);
});

test("constructors reject what the format forbids", () => {
  for (const bad of [1.5, NaN, Infinity, 2 ** 53, "01", "-0", "+1", " 1", ""]) {
    assert.throws(() => vint(bad), InvalidValue, String(bad));
  }
  assert.throws(() => vstring("\ud800"), InvalidValue);
  assert.throws(() => vmodel("1abc"), InvalidValue);
  assert.throws(() => vbool("true"), InvalidValue);
  assert.throws(
    () =>
      vmap([
        [vint(1), vnull()],
        [vint(1), vint(2)],
      ]),
    InvalidValue,
  );
});

test("values are frozen snapshots", () => {
  const v = vlist([vint(1)]);
  assert.ok(Object.isFrozen(v));
  assert.ok(Object.isFrozen(v.value));
  assert.ok(Object.isFrozen(v.value[0]));
});

test("record fields sort by UTF-8 bytes, not UTF-16 code units", () => {
  // U+FF61 sorts before U+1F600 in UTF-16 code units but after it in UTF-8.
  const v = vrecord({ "\u{1F600}": vnull(), "｡": vnull() });
  assert.deepEqual(
    v.value.map(([f]) => f),
    ["｡", "\u{1F600}"],
  );
});

test("accessors check the type", () => {
  assert.equal(asString(vstring("s")), "s");
  assert.equal(asInt(vint(5)), 5n);
  assert.equal(asBool(vbool(false)), false);
  assert.deepEqual(asBytes(vbytes(new Uint8Array([1]))), new Uint8Array([1]));
  assert.throws(() => asString(vint(1)), /expected string, got int/);
});

test("native conversion round-trips", () => {
  const native = {
    n: null,
    b: true,
    i: 3,
    big: 2n ** 70n,
    s: "x",
    l: [1, "a"],
    bytes: new Uint8Array([9]),
    set: new Set([2, 1]),
    map: new Map([[1, "one"]]),
  };
  const v = fromNative(native);
  assert.equal(v.type, "record");
  const back = toNative(v);
  assert.equal(back.n, null);
  assert.equal(back.i, 3);
  assert.equal(back.big, 2n ** 70n);
  assert.deepEqual(back.l, [1, "a"]);
  assert.deepEqual(back.bytes, new Uint8Array([9]));
  assert.deepEqual(back.set, [1, 2]);
  assert.deepEqual(back.map, [[1, "one"]]);
  assert.throws(() => fromNative(1.5), InvalidValue);
  assert.throws(() => fromNative(undefined), InvalidValue);
});
