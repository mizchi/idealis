import { readFile } from "node:fs/promises";
import { beforeAll, expect, test } from "vite-plus/test";
import {
  createEngine,
  type Engine,
} from "../../tools/idealis-playground/engine.js";

const load = async (engine: Engine) =>
  createEngine(
    engine,
    await readFile(
      `crates/${engine}/target/wasm32-unknown-unknown/release/${engine}.wasm`,
    ),
  );

let rtla: Awaited<ReturnType<typeof load>>;
let ralloy: Awaited<ReturnType<typeof load>>;
beforeAll(async () => {
  [rtla, ralloy] = await Promise.all([load("rtla"), load("ralloy")]);
});

test("rtla returns ASTs for modules, expressions, and TLC configs", () => {
  expect(
    rtla({
      engine: "rtla",
      kind: "module",
      source: "---- MODULE Counter ----\nInit == TRUE\n====",
    }),
  ).toMatchObject({
    status: "parsed",
    output: { name: "Counter", definitions: [{ name: "Init" }] },
  });
  expect(
    rtla({ engine: "rtla", kind: "expression", source: "∀ i ∈ {1, 2}: i ≤ 2" }),
  ).toMatchObject({ status: "parsed", output: { kind: "Forall" } });
  expect(
    rtla({ engine: "rtla", kind: "config", source: "INIT Init\nNEXT Next" }),
  ).toMatchObject({ status: "parsed", output: { init: "Init", next: "Next" } });
});

test("rtla returns source locations and can parse again after a syntax error", () => {
  expect(
    rtla({ engine: "rtla", kind: "expression", source: "1 = 2 = 3" }),
  ).toMatchObject({
    status: "syntax",
    output: { kind: "syntax", location: { line: 1 } },
  });
  expect(
    rtla({ engine: "rtla", kind: "expression", source: "42" }),
  ).toMatchObject({ status: "parsed", output: { kind: "Number", value: 42 } });
});

const relational = {
  engine: "ralloy",
  source: `sig Node {}
pred HasNode { some Node }
run HasNode for 2 but exactly 2 Node, 0 Int
assert NoNode { no Node }
Rule: check NoNode for 2 but exactly 2 Node, 0 Int`,
  maxWork: 100_000,
} as const;

test("ralloy resolves the selected run or check and returns its witness", () => {
  expect(ralloy({ ...relational, command: 0 })).toMatchObject({
    status: "instance",
    output: {
      command: { kind: "run" },
      instance: {
        signatures: { Node: [expect.any(String), expect.any(String)] },
      },
    },
  });
  expect(ralloy({ ...relational, command: 1 })).toMatchObject({
    status: "counterexample",
    output: {
      command: { kind: "check", label: "Rule" },
      instance: {
        signatures: { Node: [expect.any(String), expect.any(String)] },
      },
    },
  });
});

test("ralloy distinguishes work exhaustion from invalid input", () => {
  expect(ralloy({ ...relational, command: 0, maxWork: 0 })).toMatchObject({
    status: "unknown",
    output: { instance: null },
  });
  expect(ralloy({ ...relational, command: 0, source: "/*" })).toMatchObject({
    status: "syntax",
    output: { kind: "syntax" },
  });
});

test("ralloy preserves a temporal counterexample and its loop index", async () => {
  const source = await readFile(
    "crates/ralloy/tests/alloy/temporal/lights.als",
    "utf8",
  );
  expect(
    ralloy({ engine: "ralloy", source, command: 1, maxWork: 1_000_000 }),
  ).toMatchObject({
    status: "counterexample",
    output: {
      command: { label: "StaysRed" },
      instance: { trace: expect.any(Array), back: expect.any(Number) },
    },
  });
});
