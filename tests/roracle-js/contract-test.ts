import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import {
  benchGroup,
  checkGroup,
  coveredNanoseconds,
  createOracleWasm,
  createSpanRecorder,
  type HostClock,
  nanosecondClock,
  OracleError,
  replayGroup,
} from "../../packages/idealis/src/oracle.js";
import { assertSession, wasmFile } from "./contract.js";
import { kinds } from "./fixture.js";
import { runSession } from "./session.js";

const wasm = await readFile(wasmFile);

test("Node.js gives the reports of the native code", async () => {
  await assertSession(
    await runSession(wasm, {
      name: "host",
      unit: "ns",
      now: () => process.hrtime.bigint(),
    }),
  );
});

test("clock units become nanoseconds since the first reading", () => {
  const read = (unit: HostClock["unit"], values: (number | bigint)[]) => {
    const clock = nanosecondClock({
      name: "host",
      unit,
      now: () => values.shift() ?? 0,
    });
    return values.map(() => 0).map(() => clock.now());
  };
  assert.deepEqual(read("ms", [100, 100.005, 101]), [0, 5000, 1_000_000]);
  assert.deepEqual(read("us", [7, 8.5]), [0, 1500]);
  // Beyond 2^53, where a number would lose single nanoseconds.
  const start = 2n ** 60n;
  assert.deepEqual(read("ns", [start, start + 1n]), [0, 1]);
  assert.throws(() => read("ns", [1n, 2]), OracleError);
});

const double = (input: number) => ({
  kind: "value" as const,
  value: input * 2,
});
const plain = (now: () => number, unit: HostClock["unit"] = "ns") =>
  createOracleWasm(wasm).then((oracle) =>
    benchGroup(
      oracle,
      {
        group: "plain",
        reference: { id: "oracle", run: double },
        implementations: [
          { id: "sync", run: double },
          { id: "async", run: async (input: number) => double(input) },
        ],
        cases: [{ id: "one", input: 1 }],
      },
      {
        baseline: "sync",
        basis: "call",
        samples: 2,
        target_sample_ns: 100,
        max_iterations: 100,
      },
      nanosecondClock({ name: "host", unit, now }),
    ),
  );

test("a clock that is too coarse, stopped or running backwards gives no ratio", async () => {
  let ticks = 0;
  // One iteration takes 7 ticks and the clock moves every 50.
  const clock = nanosecondClock({
    name: "host",
    unit: "us",
    now: () => Math.floor(ticks / 50),
  });
  const coarse = await benchGroup(
    await createOracleWasm(wasm),
    {
      group: "coarse",
      reference: { id: "oracle", run: double },
      implementations: [
        {
          id: "target",
          measure: (input: number, iterations: number) => {
            const start = clock.now();
            ticks += 7 * iterations;
            return {
              observation: double(input),
              elapsed_ns: clock.now() - start,
              iterations,
              checked: "last",
            };
          },
        },
      ],
      cases: [{ id: "one", input: 1 }],
    },
    { baseline: "target", samples: 2, target_sample_ns: 10_000 },
    clock,
  );
  assert.equal(coarse.status, "matched");
  const target = coarse.cases[0]?.measurements[0];
  assert.equal(target?.calibration[0]?.kernel_ns, 0);
  assert.ok((target?.iterations ?? 0) >= 70);

  const pair = await plain(() => Math.floor(ticks++ / 50), "us");
  assert.equal(
    pair.failure?.phase,
    "clock",
    "each call takes less than a tick",
  );

  for (const now of [() => 5, () => -ticks++]) {
    const report = await plain(now);
    assert.equal(report.status, "unknown");
    assert.equal(report.failure?.phase, "clock");
    for (const target of report.cases[0]?.measurements ?? [])
      assert.equal(target.speedup, null);
  }
});

test("a rejected call and a changed input are errors of that implementation", async () => {
  const oracle = await createOracleWasm(wasm);
  const report = await checkGroup(oracle, {
    group: "faults",
    reference: { id: "oracle", run: () => ({ kind: "value", value: [1] }) },
    implementations: [
      {
        id: "changes-input",
        run: (input: number[]) => {
          input.push(2);
          return { kind: "value", value: [1] };
        },
      },
      { id: "rejects", run: () => Promise.reject(new Error("lost")) },
      { id: "good", run: (input) => ({ kind: "value", value: input }) },
    ],
    cases: [{ id: "one", input: [1] }],
  });
  assert.deepEqual(
    report.cases[0]?.comparisons.map(({ status }) => status),
    ["error", "error", "matched"],
  );
});

test("replay needs a consistent record and does not run the reference", async () => {
  const oracle = await createOracleWasm(wasm);
  const saved = await checkGroup(oracle, kinds());
  const group = kinds();
  const replayed = await replayGroup(
    oracle,
    {
      ...group,
      reference: { id: "oracle", run: () => assert.fail("must not run") },
      cases: [],
    },
    JSON.parse(JSON.stringify(saved)),
  );
  assert.deepEqual(replayed, saved);
  const edited = structuredClone(saved);
  edited.status = "matched";
  await assert.rejects(replayGroup(oracle, group, edited), OracleError);
});

test("groups and settings are rejected before anything runs", async () => {
  const oracle = await createOracleWasm(wasm);
  const never = () => assert.fail("must not run");
  const group = {
    group: "bad",
    reference: { id: "oracle", run: never },
    implementations: [{ id: "a", run: never }],
    cases: [{ id: "one", input: 1 }],
  };
  await assert.rejects(checkGroup(oracle, { ...group, cases: [] }));
  await assert.rejects(
    checkGroup(oracle, {
      ...group,
      implementations: [...group.implementations, ...group.implementations],
    }),
  );
  const clock = nanosecondClock({ name: "host", unit: "ns", now: never });
  for (const options of [
    { baseline: "b" },
    { baseline: "a" },
    { baseline: "a", basis: "call" as const, samples: 0 },
    { baseline: "a", basis: "call" as const, max_evaluations: 3 },
  ])
    await assert.rejects(benchGroup(oracle, group, options, clock));
});

test("overlapping spans are counted once and only on their own clock", async () => {
  let now = 0;
  const recorder = createSpanRecorder({ name: "host", now: () => now });
  await recorder.measureAsync("wait", async () => {
    now = 10;
    recorder.measure("read", () => {
      now = 30;
    });
  });
  assert.throws(() =>
    recorder.measure("lost", () => {
      throw new Error("lost");
    }),
  );
  assert.deepEqual(
    recorder.spans.map(({ name }) => name),
    ["read", "wait"],
  );
  assert.equal(coveredNanoseconds(recorder.spans, "host"), 30);
  assert.equal(coveredNanoseconds(recorder.spans, "gpu"), undefined);
});
