// Portable values (tagged JSON) for idealis. See docs/portable-core.md.
// A value is a frozen plain object with the same shape as the JSON, e.g.
// { type: "int", value: "42" }. Integers are canonical decimal strings.

export class InvalidValue extends Error {
  constructor(message) {
    super(message);
    this.name = "InvalidValue";
  }
}

const INT_RE = /^(?:0|-?[1-9][0-9]*)$/;
const BYTES_RE = /^(?:[0-9a-f]{2})*$/;
const MODEL_VALUE_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const encoder = new TextEncoder();

const fail = (message) => {
  throw new InvalidValue(message);
};

const isPlainObject = (x) =>
  x !== null &&
  typeof x === "object" &&
  (Object.getPrototypeOf(x) === Object.prototype ||
    Object.getPrototypeOf(x) === null);

const checkScalarString = (what, s) => {
  if (typeof s !== "string") fail(`${what} must be a string`);
  if (!s.isWellFormed()) fail(`${what} is not a Unicode scalar string`);
  return s;
};

/** Compares two strings by their UTF-8 bytes. */
const compareUtf8 = (a, b) => {
  const x = encoder.encode(a);
  const y = encoder.encode(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    if (x[i] !== y[i]) return x[i] - y[i];
  }
  return x.length - y.length;
};

const deepFreeze = (v) => {
  if (Array.isArray(v.value)) {
    Object.freeze(v.value);
    for (const item of v.value) {
      if (Array.isArray(item)) Object.freeze(item);
    }
  }
  return Object.freeze(v);
};

/**
 * Validates a portable value (as decoded from JSON) and returns its canonical
 * form: records, sets and maps sorted, sets deduplicated, the result frozen.
 * Throws InvalidValue for anything that is not a portable value.
 */
export function canonicalize(v) {
  if (!isPlainObject(v) || typeof v.type !== "string") {
    fail(`not a portable value: ${describe(v)}`);
  }
  const t = v.type;
  const extra = Object.keys(v).filter((k) => k !== "type" && k !== "value");
  if (extra.length > 0) fail(`${t}: unexpected field(s) ${extra.sort()}`);
  if (t === "null") {
    if ("value" in v) fail("null: must not have value");
    return Object.freeze({ type: "null" });
  }
  if (!("value" in v)) fail(`${t}: missing value`);
  const x = v.value;
  switch (t) {
    case "bool":
      if (typeof x !== "boolean") fail("bool: value must be true or false");
      return Object.freeze({ type: t, value: x });
    case "int":
      if (typeof x !== "string") fail("int: value must be a string");
      if (!INT_RE.test(x) || x === "-0") {
        fail(`int: not a canonical integer: ${JSON.stringify(x)}`);
      }
      return Object.freeze({ type: t, value: x });
    case "string":
      return Object.freeze({ type: t, value: checkScalarString("string", x) });
    case "model-value":
      if (typeof x !== "string" || !MODEL_VALUE_RE.test(x)) {
        fail("model-value: name must match [A-Za-z_][A-Za-z0-9_]*");
      }
      return Object.freeze({ type: t, value: x });
    case "bytes":
      if (typeof x !== "string" || !BYTES_RE.test(x)) {
        fail("bytes: value must be lower even-length hex");
      }
      return Object.freeze({ type: t, value: x });
    case "list":
    case "set":
    case "record":
    case "map":
      if (!Array.isArray(x)) fail(`${t}: value must be an array`);
      return deepFreeze({ type: t, value: canonicalItems(t, x) });
    default:
      return fail(`unknown type ${JSON.stringify(t)}`);
  }
}

function canonicalItems(t, x) {
  if (t === "list") return x.map(canonicalize);
  if (t === "set") {
    const byKey = new Map();
    for (const item of x) {
      const c = canonicalize(item);
      byKey.set(JSON.stringify(c), c);
    }
    return [...byKey.keys()].sort(compareUtf8).map((k) => byKey.get(k));
  }
  const pairs = x.map((p) => {
    if (!Array.isArray(p) || p.length !== 2) {
      fail(`${t}: entry must be a [${t === "map" ? "key" : "field"}, value]`);
    }
    return p;
  });
  if (t === "record") {
    const seen = new Set();
    const out = pairs.map(([f, fv]) => {
      checkScalarString("record: field", f);
      if (seen.has(f)) fail(`record: duplicate field ${JSON.stringify(f)}`);
      seen.add(f);
      return [f, canonicalize(fv)];
    });
    return out.sort((a, b) => compareUtf8(a[0], b[0]));
  }
  const seen = new Set();
  const out = pairs.map(([k, kv]) => {
    const key = canonicalize(k);
    const json = JSON.stringify(key);
    if (seen.has(json)) fail(`map: duplicate key ${json}`);
    seen.add(json);
    return [json, [key, canonicalize(kv)]];
  });
  return out.sort((a, b) => compareUtf8(a[0], b[0])).map(([, p]) => p);
}

function describe(v) {
  if (v === undefined) return "undefined";
  try {
    return JSON.stringify(v) ?? String(v);
  } catch {
    return String(v);
  }
}

/** Canonical JSON text of a value (validated first). */
export function encodeCanonical(v) {
  return JSON.stringify(canonicalize(v));
}

/** Parses tagged JSON text and returns the canonical value. */
export function decode(text) {
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch (e) {
    fail(`invalid JSON: ${e.message}`);
  }
  return canonicalize(parsed);
}

// ---- constructors ----------------------------------------------------------

export const vnull = () => canonicalize({ type: "null" });

export function vbool(b) {
  if (typeof b !== "boolean") fail("bool: expected a boolean");
  return canonicalize({ type: "bool", value: b });
}

/** Accepts a safe integer, a bigint, or a canonical decimal string. */
export function vint(n) {
  if (typeof n === "bigint")
    return canonicalize({ type: "int", value: `${n}` });
  if (typeof n === "number") {
    if (!Number.isSafeInteger(n)) {
      fail(`int: ${n} is not a safe integer (use a bigint or a string)`);
    }
    return canonicalize({ type: "int", value: `${n === 0 ? 0 : n}` });
  }
  return canonicalize({ type: "int", value: n });
}

export const vstring = (s) => canonicalize({ type: "string", value: s });

export const vmodel = (name) =>
  canonicalize({ type: "model-value", value: name });

/** Raw bytes to a bytes value (lower hex). */
export function vbytes(bytes) {
  if (!(bytes instanceof Uint8Array)) fail("bytes: expected a Uint8Array");
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0"));
  return canonicalize({ type: "bytes", value: hex.join("") });
}

export const vlist = (items) => canonicalize({ type: "list", value: items });

export const vset = (items) => canonicalize({ type: "set", value: items });

/** A record from a plain object of values, or from [field, value] pairs. */
export function vrecord(fields) {
  const pairs = Array.isArray(fields) ? fields : Object.entries(fields);
  return canonicalize({ type: "record", value: pairs });
}

/** A map from [key, value] pairs of values. */
export const vmap = (pairs) => canonicalize({ type: "map", value: pairs });

// ---- accessors -------------------------------------------------------------

function expect(v, type) {
  if (!isPlainObject(v) || v.type !== type) {
    const got =
      isPlainObject(v) && typeof v.type === "string" ? v.type : "a non-value";
    fail(`expected ${type}, got ${got}`);
  }
  return v.value;
}

export const asBool = (v) => expect(v, "bool");
export const asInt = (v) => BigInt(expect(v, "int"));
export const asString = (v) => expect(v, "string");
export const asModelValue = (v) => expect(v, "model-value");

export function asBytes(v) {
  const hex = expect(v, "bytes");
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

// ---- native conversion -----------------------------------------------------

/**
 * null → null, bool → boolean, int → number when safe else bigint,
 * string / model-value → string, bytes → Uint8Array, list / set → array,
 * record → plain object, map → array of [key, value].
 */
export function toNative(v) {
  const c = canonicalize(v);
  switch (c.type) {
    case "null":
      return null;
    case "bool":
    case "string":
    case "model-value":
      return c.value;
    case "int": {
      const n = BigInt(c.value);
      const small = Number(n);
      return Number.isSafeInteger(small) ? small : n;
    }
    case "bytes":
      return asBytes(c);
    case "list":
    case "set":
      return c.value.map(toNative);
    case "record":
      return Object.fromEntries(c.value.map(([f, fv]) => [f, toNative(fv)]));
    default:
      return c.value.map(([k, kv]) => [toNative(k), toNative(kv)]);
  }
}

/**
 * null, boolean, safe integer, bigint, string, Uint8Array, Array (list),
 * Set (set), Map (map) and plain objects (record) to a portable value.
 */
export function fromNative(x) {
  if (x === null) return vnull();
  switch (typeof x) {
    case "boolean":
      return vbool(x);
    case "number":
    case "bigint":
      return vint(x);
    case "string":
      return vstring(x);
    default:
  }
  if (x instanceof Uint8Array) return vbytes(x);
  if (Array.isArray(x)) return vlist(x.map(fromNative));
  if (x instanceof Set) return vset([...x].map(fromNative));
  if (x instanceof Map) {
    return vmap([...x].map(([k, kv]) => [fromNative(k), fromNative(kv)]));
  }
  if (isPlainObject(x)) {
    return vrecord(Object.entries(x).map(([f, fv]) => [f, fromNative(fv)]));
  }
  return fail(`cannot convert ${describe(x)} to a portable value`);
}
