import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { sweepCell } from "../../evals/experiments/call-by-need/sweep-cell.js";
import type { Input } from "../../evals/experiments/nesting-chains/outcome.js";

const input: Input = { source: "s", config: "c", irVersion: 2 };
const directory = mkdtempSync(join(tmpdir(), "sweep-test-"));

const mock = (name: string, body: string): string => {
  const path = join(directory, name);
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
  return path;
};
const compiling = (onCheck: string): string =>
  mock(
    `mock-${Math.abs(onCheck.length)}-${onCheck.replace(/\W/g, "")}`,
    `req=$(cat)\ncase "$req" in\n*compile-tla*) echo '{"kind":"compiled","program":{"p":1}}';;\n*) ${onCheck};;\nesac`,
  );

test("a compile step that outlives the limit is a timeout with no reply", () => {
  const cell = sweepCell(
    mock("sleeper", "cat >/dev/null; sleep 30"),
    input,
    9,
    300,
  );
  assert.equal(cell.stage, "compile");
  assert.deepEqual(cell.termination, { kind: "timeout", limitMs: 300 });
  assert.equal(cell.reply, null);
});

test("a check step that outlives the limit is a timeout with no reply", () => {
  const cell = sweepCell(compiling("sleep 30"), input, 9, 800);
  assert.equal(cell.stage, "check");
  assert.deepEqual(cell.termination, { kind: "timeout", limitMs: 800 });
  assert.equal(cell.reply, null);
});

test("a binary that kills itself is a signal, not a timeout or an empty reply", () => {
  const cell = sweepCell(compiling("kill -9 $$"), input, 9, 20_000);
  assert.equal(cell.stage, "check");
  assert.deepEqual(cell.termination, { kind: "signal", signal: "SIGKILL" });
  assert.equal(cell.reply, null);
});

test("a nonzero exit status is its own outcome", () => {
  const cell = sweepCell(compiling("echo partial; exit 3"), input, 9, 20_000);
  assert.deepEqual(cell.termination, { kind: "exit", status: 3 });
  assert.equal(cell.reply, "partial");
  const compileFailure = sweepCell(
    mock("fails", "cat >/dev/null; exit 4"),
    input,
    9,
    20_000,
  );
  assert.equal(compileFailure.stage, "compile");
  assert.deepEqual(compileFailure.termination, { kind: "exit", status: 4 });
});

test("a missing binary is a spawn error", () => {
  const cell = sweepCell(join(directory, "absent"), input, 9, 20_000);
  assert.deepEqual(cell.termination, { kind: "spawn-error", code: "ENOENT" });
  assert.equal(cell.reply, null);
});

test("a finished check keeps its reply and the compile step shares the cell limit", () => {
  const cell = sweepCell(
    compiling(`echo '{"kind":"safety"}'`),
    input,
    9,
    20_000,
  );
  assert.equal(cell.stage, "check");
  assert.deepEqual(cell.termination, { kind: "exit", status: 0 });
  assert.equal(cell.reply, '{"kind":"safety"}');
  const slow = sweepCell(
    mock(
      "slow-compile",
      `cat >/dev/null; sleep 1; echo '{"kind":"compiled","program":{}}'`,
    ),
    input,
    9,
    600,
  );
  assert.deepEqual(slow.termination, { kind: "timeout", limitMs: 600 });
});

test("a refused compile reply is saved at the compile stage without a check", () => {
  const cell = sweepCell(
    mock("refuses", `cat >/dev/null; echo '{"kind":"error","message":"no"}'`),
    input,
    9,
    20_000,
  );
  assert.equal(cell.stage, "compile");
  assert.deepEqual(cell.termination, { kind: "exit", status: 0 });
  assert.equal(cell.reply, '{"kind":"error","message":"no"}');
});
