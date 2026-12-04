// Driver side of the idealis stdio driver protocol (docs/stdio-driver.md).
// The host (`idealis drive`) sends one JSON request per line; the driver
// answers each with exactly one JSON line. Stops at EOF on input.
import { createInterface } from "node:readline";
import { canonicalize } from "./value.js";

export const PROTOCOL = "idealis.stdio-driver";
export const VERSION = 1;

const DECIMAL_RE = /^(?:0|-?[1-9][0-9]*)$/;

class RequestError extends Error {}

const reject = (message) => {
  throw new RequestError(message);
};

const oneLine = (e) => {
  const text =
    e instanceof Error ? e.message : e === undefined ? "" : String(e);
  return text.replace(/\s*\n\s*/g, " ").trim() || "unknown error";
};

function indexField(req, name) {
  const v = req[name];
  if (!Number.isSafeInteger(v) || v < 0) reject(`missing or invalid ${name}`);
  return v;
}

function wireValue(what, v) {
  try {
    return canonicalize(v);
  } catch (e) {
    return reject(`invalid ${what}: ${oneLine(e)}`);
  }
}

function observation(v) {
  try {
    return canonicalize(v);
  } catch (e) {
    return reject(`callback returned an invalid observation: ${oneLine(e)}`);
  }
}

function event(e) {
  if (e === null || typeof e !== "object")
    reject("run event must be an object");
  for (const k of ["process", "index"]) {
    if (!Number.isSafeInteger(e[k]) || e[k] < 0) {
      reject(`run event without a valid ${k}`);
    }
  }
  if (e.kind !== "invoke" && e.kind !== "return") {
    reject("run event kind must be invoke or return");
  }
  const at =
    typeof e.at === "bigint" || Number.isSafeInteger(e.at) ? `${e.at}` : e.at;
  if (typeof at !== "string" || !DECIMAL_RE.test(at) || at === "-0") {
    reject("run event at must be a decimal integer");
  }
  const out = { process: e.process, index: e.index, kind: e.kind, at };
  if (e.kind === "return") out.observation = observation(e.observation);
  return out;
}

async function dispatch(callbacks, req) {
  switch (req.op) {
    case "hello":
      if (req.protocol !== PROTOCOL) {
        reject(`unsupported protocol: ${JSON.stringify(req.protocol)}`);
      }
      if (req.version !== VERSION) {
        reject(`unsupported version: ${JSON.stringify(req.version)}`);
      }
      await callbacks.hello?.(req.model);
      return { ok: true, version: VERSION };
    case "reset": {
      const c = indexField(req, "case");
      return { ok: true, observation: observation(await callbacks.reset(c)) };
    }
    case "step": {
      const c = indexField(req, "case");
      const index = indexField(req, "index");
      if (!("action" in req)) reject("missing action");
      const action = wireValue("action", req.action);
      const obs = await callbacks.step(action, c, index);
      return { ok: true, observation: observation(obs) };
    }
    case "run": {
      if (!callbacks.run) {
        reject("this driver does not support run (no run callback)");
      }
      const c = indexField(req, "case");
      const procs = req.processes;
      if (!Array.isArray(procs) || !procs.every(Array.isArray)) {
        reject("missing or invalid processes");
      }
      const processes = procs.map((p) => p.map((a) => wireValue("action", a)));
      const events = await callbacks.run(processes, c);
      if (!Array.isArray(events)) {
        reject("run callback must return an array of events");
      }
      return { ok: true, events: events.map(event) };
    }
    case "end":
      await callbacks.end?.(indexField(req, "case"));
      return { ok: true };
    case "bye":
      return { ok: true };
    default:
      return reject(`unknown op: ${req.op}`);
  }
}

/**
 * Handles one request line and resolves to the response object, or to
 * undefined for a blank line. Never rejects: failures become ok:false.
 */
export async function handleLine(callbacks, line) {
  const text = line.replace(/\r$/, "");
  if (text.trim() === "") return undefined;
  let req;
  try {
    req = JSON.parse(text);
  } catch (e) {
    return { ok: false, error: `invalid JSON: ${oneLine(e)}` };
  }
  if (req === null || typeof req !== "object" || Array.isArray(req)) {
    return { ok: false, error: "request must be a JSON object" };
  }
  if (typeof req.op !== "string") return { ok: false, error: "missing op" };
  try {
    return await dispatch(callbacks, req);
  } catch (e) {
    return { ok: false, error: oneLine(e) };
  }
}

function checkCallbacks(callbacks) {
  for (const k of ["reset", "step"]) {
    if (typeof callbacks?.[k] !== "function") {
      throw new TypeError(`runDriver: the ${k} callback is required`);
    }
  }
  for (const k of ["hello", "run", "end"]) {
    if (callbacks[k] !== undefined && typeof callbacks[k] !== "function") {
      throw new TypeError(`runDriver: ${k} must be a function`);
    }
  }
}

const write = (stream, writeFn, text) =>
  new Promise((resolve, rejectWrite) => {
    writeFn.call(stream, text, (err) => (err ? rejectWrite(err) : resolve()));
  });

/**
 * Serves the protocol on input / output (process.stdin / process.stdout by
 * default) until EOF and resolves to the number of requests answered.
 * While it serves process.stdout, anything else written to stdout (for
 * example console.log in the SUT) is sent to stderr instead.
 */
export async function runDriver(callbacks, options = {}) {
  checkCallbacks(callbacks);
  const input = options.input ?? process.stdin;
  const output = options.output ?? process.stdout;
  const protocolWrite = output.write;
  const guard = output === process.stdout;
  const ownWrite = Object.hasOwn(output, "write");
  if (guard) {
    process.stdout.write = (...args) => process.stderr.write(...args);
  }
  let count = 0;
  try {
    const lines = createInterface({ input, crlfDelay: Infinity });
    for await (const line of lines) {
      const res = await handleLine(callbacks, line);
      if (res === undefined) continue;
      await write(output, protocolWrite, JSON.stringify(res) + "\n");
      count += 1;
    }
  } finally {
    if (guard && ownWrite) process.stdout.write = protocolWrite;
    else if (guard) delete process.stdout.write;
  }
  return count;
}
