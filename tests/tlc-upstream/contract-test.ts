import assert from "node:assert/strict";
import { test } from "node:test";
import {
  inventory,
  moduleReferences,
  mergeRows,
  type Row,
} from "../../evals/experiments/tlc-upstream/corpus.js";
import {
  observeTlc,
  observeCandidate,
  confirmViolationOrder,
} from "../../evals/experiments/tlc-upstream/observe.js";

test("every configuration is inventoried and alternate module names are explicit", () => {
  assert.deepEqual(
    inventory([
      "Unconfigured.tla",
      "Model.tla",
      "Model.cfg",
      "Loop/SystemLoopWeakFair.cfg",
      "Loop/SystemLoop.tla",
      "Missing.cfg",
      "Readme.md",
    ]),
    {
      cases: [
        {
          config: "Loop/SystemLoopWeakFair.cfg",
          module: "Loop/SystemLoop.tla",
        },
        { config: "Missing.cfg", module: null },
        { config: "Model.cfg", module: "Model.tla" },
      ],
      unconfigured: ["Unconfigured.tla"],
    },
  );
});

test("dependency scanning skips nested comments and strings", () => {
  assert.deepEqual(
    moduleReferences(String.raw`---- MODULE A ----
EXTENDS Integers, Local
(* INSTANCE Ignored (* INSTANCE Nested *) *)
M == INSTANCE External
N == "INSTANCE String"
\* INSTANCE Line
====
`),
    ["Integers", "Local", "External"],
  );
});

const message = (code: number, text: string) =>
  `@!@!@STARTMSG ${code}:0 @!@!@\n${text}\n@!@!@ENDMSG ${code} @!@!@\n`;
const tlc = (stdout: string, exit = 0) =>
  observeTlc({ exit, stdout, stderr: "", error: null, signal: null });
test("TLC acknowledgement and closed exploration are both needed for completion", () => {
  const done = message(2193, "complete") + message(2186, "done");
  assert.equal(tlc(done).status, "reference-error");
  assert.equal(
    tlc(
      done +
        message(
          2199,
          "7 states generated, 4 distinct states found, 2 states left on queue.",
        ),
    ).status,
    "reference-error",
  );
  assert.deepEqual(
    tlc(
      done +
        message(
          2199,
          "7 states generated, 4 distinct states found, 0 states left on queue.",
        ),
    ),
    { status: "complete", states: 4, generated: 7 },
  );
  assert.equal(
    tlc(
      done +
        message(
          2199,
          "0 states generated, 0 distinct states found, 0 states left on queue.",
        ),
    ).status,
    "empty",
  );
  assert.deepEqual(
    tlc(
      message(2107, "Invariant Safe is violated by the initial state:\nx = 9"),
      12,
    ),
    {
      status: "invariant-violation",
      states: null,
      generated: null,
      name: "Safe",
      length: 1,
    },
  );
  assert.equal(
    tlc(
      message(2116, "Temporal properties were violated.") +
        message(2217, "1: <Initial predicate>\nx = 0"),
      13,
    ).status,
    "liveness-violation",
  );
});

test("the merge rejects missing shards, duplicate cases and swapped shard assignments", () => {
  const ids = ["a", "b", "c"];
  const row = (config: string): Row => ({
    config,
    status: "unmapped",
    differences: [],
  });
  const records = [
    { manifest: "m", shard: 0, rows: [row("a"), row("c")] },
    { manifest: "m", shard: 1, rows: [row("b")] },
  ];
  assert.deepEqual(
    mergeRows(ids, 2, "m", records).map(({ config }) => config),
    ids,
  );
  assert.throws(() => mergeRows(ids, 2, "m", records.slice(1)));
  assert.throws(() =>
    mergeRows(ids, 2, "m", [
      { ...records[0]!, rows: [row("a"), row("a")] },
      records[1]!,
    ]),
  );
  assert.throws(() =>
    mergeRows(ids, 2, "m", [
      { ...records[0]!, shard: 1 },
      { ...records[1]!, shard: 0 },
    ]),
  );
});

test("TLC initial action property violations retain the property name and first state", () => {
  assert.deepEqual(
    tlc(
      message(2108, "Property Always is violated by the initial state:\nx = 9"),
      13,
    ),
    {
      status: "property-violation",
      states: null,
      generated: null,
      name: "Always",
      length: 1,
    },
  );
});

test("liveness versus deadlock remains a difference until final TLC reproduces the deadlock", () => {
  const result = observeCandidate({
    exit: 0,
    signal: null,
    error: null,
    stdout: JSON.stringify({
      kind: "safety",
      result: {
        status: "deadlock",
        states: 4,
        generated: 7,
        depth: 0,
        work: 8,
        reason: null,
        violation: { name: "deadlock", trace: [{ action: null, values: [] }] },
      },
    }),
    stderr: "",
  });
  const row: Row = {
    config: "Mixed.cfg",
    status: "difference",
    differences: ["Verdict differs"],
  };
  const primary = tlc(message(2116, "Temporal properties were violated."), 13);
  const final = tlc(
    message(2114, "Deadlock reached.") +
      message(2217, "1: <Initial predicate>") +
      message(
        2199,
        "7 states generated, 4 distinct states found, 2 states left on queue.",
      ),
    11,
  );
  assert.equal(
    confirmViolationOrder(row, primary, final, result).status,
    "violation-order",
  );
  assert.deepEqual(
    confirmViolationOrder(row, primary, { ...final, generated: 8 }, result),
    row,
  );
  assert.deepEqual(confirmViolationOrder(row, primary, primary, result), row);
});
