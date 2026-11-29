import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { PortableCommand } from "../../../packages/idealis/src/contracts.js";
import { decodeSafetyProgram } from "../../../packages/idealis/src/safety-program.js";
import { isRecord } from "../../../packages/idealis/src/trace.js";
import { startNative } from "../usable/native.js";

const sha256 = (value: string): string =>
  createHash("sha256").update(value).digest("hex");

const [beforePath, afterPath, output] = process.argv.slice(2);
assert.ok(
  beforePath && afterPath && output,
  "usage: large.js <before idealis-core> <after idealis-core> <out dir>",
);
mkdirSync(output);
const fixtures = "fixtures/work-width";
const source = readFileSync(join(fixtures, "WorkBudget.tla"), "utf8");
const config1300 = readFileSync(
  join(fixtures, "WorkBudget_150_1300.cfg"),
  "utf8",
);
assert.ok(config1300.includes("CONSTANT K = 1300"));
const config1000 = config1300.replace("CONSTANT K = 1300", "CONSTANT K = 1000");
const widthFirst = 4_294_967_295;
const states = 3_442_951;
const generated = 10_260_451;

const bounds = (maxWork: number) => ({
  maxDepth: 100_000,
  maxStates: 4_294_967_295,
  maxWork,
});

type Side = ReturnType<typeof startNative>;

const record: Record<string, unknown> = {};
const checkTla = (config: string, maxWork: number): PortableCommand => ({
  version: 1,
  request: {
    kind: "check-tla",
    source,
    config,
    irVersion: 2,
    bounds: bounds(maxWork),
  },
});

const text = async (
  side: Side,
  label: string,
  command: PortableCommand,
): Promise<{ raw: string; value: Record<string, unknown> }> => {
  const started = Date.now();
  const raw = await side.requestText(command);
  const value: unknown = JSON.parse(raw);
  assert.ok(isRecord(value), label);
  console.log(label, raw.slice(0, 200));
  record[label] = {
    raw,
    rawSha256: sha256(raw),
    milliseconds: Date.now() - started,
  };
  return { raw, value };
};

const resultOf = (value: Record<string, unknown>): Record<string, unknown> => {
  assert.ok(
    value.kind === "safety" && isRecord(value.result),
    JSON.stringify(value),
  );
  return value.result;
};

const before = startNative(beforePath);
const after = startNative(afterPath);
try {
  const k1000 = resultOf(
    (
      await text(
        before,
        "before-K1000-maxWork-u32max",
        checkTla(config1000, widthFirst),
      )
    ).value,
  );
  assert.equal(k1000.status, "complete");
  assert.equal(k1000.states, states);
  assert.equal(k1000.generated, generated);
  assert.equal(k1000.depth, 450);
  const beforeWork1000 = Number(k1000.work);
  const predicted = beforeWork1000 + 300 * (states + 1);
  record.prediction = { beforeWork1000, predicted };

  const controlBefore = await text(
    before,
    "before-K1300-maxWork-u32max",
    checkTla(config1300, widthFirst),
  );
  const controlAfter = await text(
    after,
    "after-K1300-maxWork-u32max",
    checkTla(config1300, widthFirst),
  );
  const control = resultOf(controlBefore.value);
  assert.deepEqual(
    [
      control.status,
      control.reason,
      control.states,
      control.generated,
      control.depth,
      control.work,
    ],
    ["bounded", "work", 3_263_873, 9_723_148, 349, widthFirst],
  );
  assert.equal(
    controlAfter.raw,
    controlBefore.raw,
    "control responses differ in bytes",
  );

  const refusedBefore = await text(
    before,
    "before-K1300-maxWork-2pow33",
    checkTla(config1300, 2 ** 33),
  );
  assert.equal(refusedBefore.value.kind, "error");
  assert.match(String(refusedBefore.value.message), /expected u32/);

  const sequential = resultOf(
    (
      await text(
        after,
        "after-K1300-maxWork-2pow33",
        checkTla(config1300, 2 ** 33),
      )
    ).value,
  );
  assert.deepEqual(
    [
      sequential.status,
      sequential.reason,
      sequential.states,
      sequential.generated,
      sequential.depth,
      sequential.violation,
    ],
    ["complete", null, states, generated, 450, null],
  );
  assert.equal(
    sequential.work,
    predicted,
    "work differs from the linear prediction",
  );
  assert.equal(sequential.work, 4_530_651_209);

  const compiled = await after.request({
    version: 1,
    request: { kind: "compile-tla", source, config: config1300, irVersion: 2 },
  });
  assert.ok(isRecord(compiled) && compiled.kind === "compiled");
  const parallel = resultOf(
    (
      await text(after, "after-K1300-maxWork-2pow33-workers4", {
        version: 1,
        request: {
          kind: "check-safety",
          program: decodeSafetyProgram(compiled.program),
          bounds: bounds(2 ** 33),
          options: { workers: 4 },
        },
      })
    ).value,
  );
  assert.deepEqual(
    [
      parallel.status,
      parallel.reason,
      parallel.states,
      parallel.generated,
      parallel.depth,
    ],
    ["complete", null, states, generated, 450],
  );
  const work = Number(parallel.work);
  assert.ok(work > widthFirst && work <= 2 ** 33, String(work));
  record.verdict = "all expectations held";
} finally {
  writeFileSync(
    join(output, "results.json"),
    `${JSON.stringify(record, null, 1)}\n`,
    {
      flag: "wx",
    },
  );
  await before.close();
  await after.close();
}
