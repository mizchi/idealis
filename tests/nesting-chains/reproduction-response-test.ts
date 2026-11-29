import assert from "node:assert/strict";
import { test } from "node:test";
import {
  type Input,
  observeResponse,
} from "../../evals/experiments/nesting-chains/outcome.js";
import type { SafetyProgram } from "../../packages/idealis/src/contracts.js";

const input: Input = { source: "", config: "", irVersion: 2 };
const program = {} as SafetyProgram;
const compiles = async (): Promise<SafetyProgram> => program;

const violation = (
  trace: readonly (readonly [number, number])[],
  probe?: string,
) => ({
  kind: "safety",
  ...(probe === undefined ? {} : { probe }),
  result: {
    status: "invariant-violation",
    work: 7,
    ...(probe === undefined ? {} : { probe }),
    violation: { trace: trace.map(([x, y]) => ({ x, y })) },
  },
});

const response = (reply: unknown) =>
  observeResponse(compiles, async () => reply, input);

test("traces of equal length that differ in a state are different responses", async () => {
  assert.notDeepEqual(
    await response(
      violation([
        [0, 0],
        [2, 0],
      ]),
    ),
    await response(
      violation([
        [0, 0],
        [2, 1],
      ]),
    ),
  );
});

test("the error code and message are part of the response", async () => {
  const error = (code: string, message: string) => ({
    kind: "error",
    code,
    message,
  });
  assert.notDeepEqual(
    await response(error("protocol", "a")),
    await response(error("protocol", "b")),
  );
  assert.notDeepEqual(
    await response(error("protocol", "a")),
    await response(error("budget", "a")),
  );
});

test("a compile failure keeps its unnormalised message", async () => {
  const failing = (message: string) =>
    observeResponse(
      async () => {
        throw new Error(message);
      },
      async () => undefined,
      input,
    );
  assert.notDeepEqual(
    await failing("Unsupported TLA input: nesting exceeds 40 at 1:2"),
    await failing("Unsupported TLA input: nesting exceeds 40 at 1:3"),
  );
});

test("only the probe is left out", async () => {
  const trace = [
    [0, 0],
    [2, 1],
  ] as const;
  assert.deepEqual(
    await response(violation(trace, "peak=1")),
    await response(violation(trace, "peak=2")),
  );
  assert.deepEqual(
    await response(violation(trace)),
    await response(violation(trace, "peak=2")),
  );
});
