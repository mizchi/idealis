import assert from "node:assert/strict";
import { PassThrough, Readable } from "node:stream";
import { test } from "node:test";
import {
  asString,
  handleLine,
  runDriver,
  vint,
  vstring,
} from "../src/index.js";

/** Feeds request lines to runDriver and returns the raw response lines. */
async function drive(callbacks, requests) {
  const input = Readable.from(
    requests
      .map((r) => (typeof r === "string" ? r : JSON.stringify(r)) + "\n")
      .join(""),
  );
  const output = new PassThrough();
  const chunks = [];
  output.on("data", (c) => chunks.push(c));
  const count = await runDriver(callbacks, { input, output });
  const lines = Buffer.concat(chunks).toString("utf8").split("\n");
  assert.equal(lines.pop(), "", "every response ends with a newline");
  return { count, lines, res: lines.map((l) => JSON.parse(l)) };
}

function counter() {
  const calls = [];
  let n = 0;
  const callbacks = {
    reset(c) {
      calls.push(["reset", c]);
      n = 0;
      return vint(n);
    },
    async step(action, c, index) {
      const name = asString(action);
      calls.push(["step", name, c, index]);
      if (name === "boom") throw new Error("boom\nsecond line");
      if (name === "raw") return 3;
      if (name === "noisy") console.log("stray stdout");
      await Promise.resolve();
      n += 1;
      return vint(n);
    },
    end(c) {
      calls.push(["end", c]);
    },
  };
  return { calls, callbacks };
}

const hello = {
  op: "hello",
  protocol: "idealis.stdio-driver",
  version: 1,
  model: "bounded-counter",
};

test("happy path: one response line per request", async () => {
  const { calls, callbacks } = counter();
  const { count, lines } = await drive(callbacks, [
    hello,
    { op: "reset", case: 0 },
    { op: "step", case: 0, index: 0, action: vstring("inc"), extra: 1 },
    { op: "step", case: 0, index: 1, action: vstring("inc") },
    { op: "end", case: 0 },
    { op: "reset", case: 1 },
    { op: "bye" },
  ]);
  assert.equal(count, 7);
  assert.deepEqual(lines, [
    '{"ok":true,"version":1}',
    '{"ok":true,"observation":{"type":"int","value":"0"}}',
    '{"ok":true,"observation":{"type":"int","value":"1"}}',
    '{"ok":true,"observation":{"type":"int","value":"2"}}',
    '{"ok":true}',
    '{"ok":true,"observation":{"type":"int","value":"0"}}',
    '{"ok":true}',
  ]);
  assert.deepEqual(calls, [
    ["reset", 0],
    ["step", "inc", 0, 0],
    ["step", "inc", 0, 1],
    ["end", 0],
    ["reset", 1],
  ]);
});

test("failures are ok:false with a one-line error and the loop continues", async () => {
  const { callbacks } = counter();
  const { count, res } = await drive(callbacks, [
    { op: "frobnicate" },
    { op: "reset", case: 0 },
    { op: "step", case: 0, index: 0, action: vstring("boom") },
    { op: "step", case: 0, index: 1, action: vstring("raw") },
    { op: "step", case: 0, index: 2, action: { type: "int", value: "01" } },
    { op: "step", case: 0, index: 3 },
    { ...hello, protocol: "other" },
    { ...hello, version: 2 },
    "not json",
    "[1]",
    { nope: 1 },
    '{"op":"step","case":0,"index":4,"action":{"type":"int","value":1}}',
    { op: "reset", case: -1 },
    { op: "step", case: 0, index: 5, action: vstring("inc") },
  ]);
  assert.equal(count, 14);
  for (const i of [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]) {
    assert.equal(res[i].ok, false, `response ${i}`);
    assert.match(res[i].error, /\S/);
    assert.doesNotMatch(res[i].error, /\n/);
  }
  assert.match(res[0].error, /unknown op: frobnicate/);
  assert.equal(res[2].error, "boom second line");
  assert.match(res[3].error, /invalid observation/);
  assert.match(res[5].error, /missing action/);
  assert.equal(res[13].ok, true, "still serving after failures");
  assert.equal(res[13].observation.value, "1");
});

test("blank lines and CR are tolerated, EOF without bye stops", async () => {
  const { callbacks } = counter();
  const { count, res } = await drive(callbacks, [
    "",
    "   ",
    JSON.stringify({ op: "reset", case: 0 }) + "\r",
  ]);
  assert.equal(count, 1);
  assert.equal(res[0].ok, true);
});

test("requests after bye are still answered until EOF", async () => {
  const { callbacks } = counter();
  const { count } = await drive(callbacks, [
    { op: "bye" },
    { op: "reset", case: 0 },
  ]);
  assert.equal(count, 2);
});

test("hello callback receives the model name", async () => {
  let seen;
  const { res } = await drive(
    { ...counter().callbacks, hello: (m) => void (seen = m) },
    [hello],
  );
  assert.equal(seen, "bounded-counter");
  assert.equal(res[0].ok, true);
});

test("stray console.log does not reach the protocol channel", async () => {
  const { callbacks } = counter();
  const originalWrite = process.stdout.write;
  const written = [];
  // Stand in for the real stdout so the test can see what reaches it.
  process.stdout.write = (chunk, ...rest) => {
    written.push(String(chunk));
    const cb = rest.find((r) => typeof r === "function");
    if (cb) cb();
    return true;
  };
  const errWrite = process.stderr.write;
  const errs = [];
  process.stderr.write = (chunk, ...rest) => {
    errs.push(String(chunk));
    const cb = rest.find((r) => typeof r === "function");
    if (cb) cb();
    return true;
  };
  try {
    const input = Readable.from(
      [
        { op: "reset", case: 0 },
        { op: "step", case: 0, index: 0, action: vstring("noisy") },
      ]
        .map((r) => JSON.stringify(r) + "\n")
        .join(""),
    );
    await runDriver(callbacks, { input });
  } finally {
    process.stdout.write = originalWrite;
    process.stderr.write = errWrite;
  }
  assert.deepEqual(written, [
    '{"ok":true,"observation":{"type":"int","value":"0"}}\n',
    '{"ok":true,"observation":{"type":"int","value":"1"}}\n',
  ]);
  assert.ok(errs.some((e) => e.includes("stray stdout")));
});

test("run op: without a run callback it is unsupported", async () => {
  const res = await handleLine(
    counter().callbacks,
    JSON.stringify({ op: "run", case: 0, processes: [[vstring("a")]] }),
  );
  assert.equal(res.ok, false);
  assert.match(res.error, /does not support run/);
});

test("run op: processes arrive as values, events go out normalized", async () => {
  let seen;
  const callbacks = {
    ...counter().callbacks,
    run(processes, c) {
      seen = [c, processes.map((p) => p.map(asString))];
      return [
        { process: 0, index: 0, kind: "invoke", at: 1 },
        { process: 0, index: 0, kind: "return", at: 2n, observation: vint(5) },
      ];
    },
  };
  const res = await handleLine(
    callbacks,
    JSON.stringify({ op: "run", case: 3, processes: [[vstring("a")], []] }),
  );
  assert.deepEqual(seen, [3, [["a"], []]]);
  assert.equal(
    JSON.stringify(res),
    '{"ok":true,"events":[{"process":0,"index":0,"kind":"invoke","at":"1"},{"process":0,"index":0,"kind":"return","at":"2","observation":{"type":"int","value":"5"}}]}',
  );
});

test("run op: malformed processes and events fail the request", async () => {
  const base = counter().callbacks;
  const run = (events) => ({ ...base, run: () => events });
  const req = (processes) => JSON.stringify({ op: "run", case: 0, processes });
  for (const processes of ["x", [1], [[{ type: "int", value: 1 }]]]) {
    const res = await handleLine(run([]), req(processes));
    assert.equal(res.ok, false, JSON.stringify(processes));
  }
  const bad = [
    "nope",
    [{ process: 0, index: 0, kind: "invoke" }],
    [{ process: -1, index: 0, kind: "invoke", at: "1" }],
    [{ process: 0, index: 0, kind: "other", at: "1" }],
    [{ process: 0, index: 0, kind: "invoke", at: "1.5" }],
    [{ process: 0, index: 0, kind: "return", at: "1", observation: 3 }],
  ];
  for (const events of bad) {
    const res = await handleLine(run(events), req([[]]));
    assert.equal(res.ok, false, JSON.stringify(events));
  }
});

test("handleLine returns undefined for a blank line", async () => {
  assert.equal(await handleLine(counter().callbacks, "  "), undefined);
});
