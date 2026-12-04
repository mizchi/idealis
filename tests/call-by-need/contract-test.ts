import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, test } from "node:test";
import {
  boundaryCells,
  closedCells,
  closedFunctionHead,
  closedShapes,
  closedSubject,
  closedTwin,
  exclusionCells,
  exhaustionCells,
  layerCells,
  letCells,
  parallelCell,
  refusalCells,
  setAsFunReference,
  setAsFunReferenceBefore,
  sharingCells,
  sharingWork,
} from "../../evals/experiments/call-by-need/sources.js";
import {
  type Compile,
  nativeFrontend,
} from "../../evals/experiments/nesting-chains/frontends.js";
import {
  bounds,
  checked,
  frontendLimit,
  type Input,
  observe,
  type Outcome,
} from "../../evals/experiments/nesting-chains/outcome.js";
import { startNative } from "../../evals/experiments/usable/native.js";
import type {
  SafetyBounds,
  SafetyProgram,
} from "../../packages/idealis/src/contracts.js";
import { PortableCoreError } from "../../packages/idealis/src/portable-value.js";
import { createPortableWasm } from "../../packages/idealis/src/portable-wasm.js";
import { compileTlaSafety } from "../../packages/idealis/src/tla-safety.js";
import { nativePath, wasmPath } from "../ci/tlc-build.js";

const core = await createPortableWasm(await readFile(wasmPath));
const native = startNative(nativePath);
after(() => native.close());

const guarded = <Value>(
  run: () => Value,
): Value | { kind: "error"; message: string } => {
  try {
    return run();
  } catch (error) {
    assert.ok(error instanceof PortableCoreError);
    return { kind: "error", message: error.message };
  }
};

const wasmCompile: Compile = async (input) => {
  const reply = core.request({
    version: 1,
    request: { kind: "compile-tla", ...input },
  });
  assert.equal(reply.kind, "compiled");
  return reply.program;
};
const typescriptCompile: Compile = async (input) => compileTlaSafety(input);
const nativeRust = nativeFrontend((command) => native.request(command));

interface Path {
  readonly label: string;
  readonly compile: Compile;
  readonly check: (
    program: SafetyProgram,
    limits: SafetyBounds,
  ) => Promise<unknown>;
}

const wasmCheck: Path["check"] = async (program, limits) =>
  guarded(() =>
    core.request({
      version: 1,
      request: { kind: "check-safety", program, bounds: limits },
    }),
  );
const nativeCheck: Path["check"] = (program, limits) =>
  native.request({
    version: 1,
    request: { kind: "check-safety", program, bounds: limits },
  });

const paths: readonly Path[] = [
  {
    label: "TS frontend to Wasm",
    compile: typescriptCompile,
    check: wasmCheck,
  },
  {
    label: "TS frontend to native",
    compile: typescriptCompile,
    check: nativeCheck,
  },
  { label: "Rust frontend Wasm", compile: wasmCompile, check: wasmCheck },
  {
    label: "Rust frontend native",
    compile: nativeRust.compile,
    check: nativeCheck,
  },
];

const outcomeWithin = async (
  path: Path,
  input: Input,
  maxWork: number,
): Promise<Outcome> => {
  const program = await path.compile(input);
  return checked(await path.check(program, { ...bounds, maxWork }));
};

const completeWith = (
  states: number,
  generated: number,
  work: number | null,
): Outcome => ({
  stage: "result",
  status: "complete",
  states,
  generated,
  work,
});
const completes = (work: number): Outcome => completeWith(1, 2, work);
const exhausted = (work: number): Outcome => ({
  stage: "result",
  status: "bounded",
  reason: "work",
  work,
});

const currentLayerCells = [
  ...layerCells.filter(({ label }) => !label.startsWith("V3 ")),
  ...[...layerCells, ...exhaustionCells]
    .filter(({ label }) => label.startsWith("V3 "))
    .map((cell) => ({ ...cell, work: 2 * Number(cell.label.slice(3)) + 6 })),
  ...boundaryCells,
];

for (const path of paths)
  for (const cell of currentLayerCells)
    test(`call by need ${cell.label} costs exactly ${cell.work} on ${path.label}`, async () => {
      assert.deepEqual(
        await outcomeWithin(path, cell.input, cell.work),
        completes(cell.work),
      );
      assert.deepEqual(
        await outcomeWithin(path, cell.input, cell.work - 1),
        exhausted(cell.work - 1),
      );
    });

for (const path of paths)
  for (const cell of letCells)
    test(`call by need ${cell.label} costs exactly ${cell.work} on ${path.label}`, async () => {
      assert.deepEqual(
        await outcomeWithin(path, cell.input, cell.work),
        completes(cell.work),
      );
      assert.deepEqual(
        await outcomeWithin(path, cell.input, cell.work - 1),
        exhausted(cell.work - 1),
      );
    });

const evaluationRefusal: Outcome = {
  stage: "check",
  message: "Safety evaluation nesting exceeds 256",
};
const frontendRefusal: Outcome = { stage: "compile", message: frontendLimit };

for (const path of paths)
  for (const cell of refusalCells)
    test(`call by need ${cell.label} keeps its ${cell.refusal} refusal on ${path.label}`, async () => {
      const observation = await observe(
        path.compile,
        (program) => path.check(program, bounds),
        cell.input,
      );
      assert.deepEqual(
        observation.outcome,
        cell.refusal === "frontend" ? frontendRefusal : evaluationRefusal,
      );
    });

for (const path of paths)
  for (const [depth] of sharingCells) {
    const work = 2 * depth + 7;
    test(`call by need sharing-work-${depth} costs exactly ${work} on ${path.label}`, async () => {
      const input = sharingWork(depth);
      assert.deepEqual(await outcomeWithin(path, input, work), completes(work));
      assert.deepEqual(
        await outcomeWithin(path, input, work - 1),
        exhausted(work - 1),
      );
    });
  }

for (const path of paths) {
  test(`call by need P (parallel-expansion input, sequential check) costs exactly ${parallelCell.work} on ${path.label}`, async () => {
    const { input, states, generated, work } = parallelCell;
    assert.deepEqual(
      await outcomeWithin(path, input, work),
      completeWith(states, generated, work),
    );
    assert.deepEqual(
      await outcomeWithin(path, input, work - 1),
      exhausted(work - 1),
    );
  });

  for (const cell of exclusionCells)
    test(`call by need exclusion ${cell.name} keeps its states and generated on ${path.label}`, async () => {
      const observed = await outcomeWithin(path, cell.input, bounds.maxWork);
      assert.equal(observed.stage, "result");
      assert.deepEqual(
        observed.stage === "result" && observed.status === "complete"
          ? { ...observed, work: null }
          : observed,
        completeWith(cell.states, cell.generated, null),
      );
    });
}

const completedWork = async (
  path: Path,
  input: Input,
  maxWork = bounds.maxWork,
): Promise<number> => {
  const outcome = await outcomeWithin(path, input, maxWork);
  assert.ok(
    outcome.stage === "result" &&
      outcome.status === "complete" &&
      outcome.work !== null,
    JSON.stringify(outcome),
  );
  return outcome.work;
};

const unlimitedWork = Number.MAX_SAFE_INTEGER;
const headWorks = new Map<string, number>();

for (const path of paths)
  test(`call by need charges the head of a closed function once on ${path.label}`, async () => {
    const growth = async (references: number) =>
      (await completedWork(
        path,
        closedFunctionHead(20, references),
        unlimitedWork,
      )) -
      (await completedWork(
        path,
        closedFunctionHead(10, references),
        unlimitedWork,
      ));
    assert.equal(await growth(3), await growth(1));
    const input = closedFunctionHead(20, 3);
    const work = await completedWork(path, input, unlimitedWork);
    headWorks.set(path.label, work);
    assert.deepEqual(await outcomeWithin(path, input, work), completes(work));
    assert.deepEqual(
      await outcomeWithin(path, input, work - 1),
      exhausted(work - 1),
    );
  });

test("call by need charges a closed function head identically on every path", () => {
  assert.equal(headWorks.size, paths.length);
  assert.equal(new Set(headWorks.values()).size, 1);
});

const rustPaths = paths.filter(({ label }) => label.startsWith("Rust"));
const setAsFunWorks = new Map<string, number>();

for (const path of rustPaths)
  test(`call by need builds a nullary SetAsFun once per check on ${path.label}`, async () => {
    const input = setAsFunReference(100);
    const work = await completedWork(path, input, unlimitedWork);
    setAsFunWorks.set(path.label, work);
    const { states, generated } = setAsFunReferenceBefore;
    assert.deepEqual(
      await outcomeWithin(path, input, work),
      completeWith(states, generated, work),
    );
    assert.deepEqual(
      await outcomeWithin(path, input, work - 1),
      exhausted(work - 1),
    );
    assert.ok(work * 20 <= setAsFunReferenceBefore.work, `${work}`);
  });

test("call by need builds a nullary SetAsFun with the same work on both Rust paths", () => {
  assert.equal(setAsFunWorks.size, rustPaths.length);
  assert.equal(new Set(setAsFunWorks.values()).size, 1);
});

const closedDifferences = async (
  path: Path,
  cell: (typeof closedCells)[number],
): Promise<readonly number[]> => {
  const differences: number[] = [];
  for (const count of cell.counts) {
    const build = closedShapes[cell.shape];
    const subject = await completedWork(path, build(closedSubject, count));
    const twin = await completedWork(path, build(closedTwin, count));
    differences.push(subject - twin);
  }
  return differences;
};

for (const path of paths)
  for (const cell of closedCells)
    test(`call by need closed constant (${cell.shape}) is evaluated once on ${path.label}`, async () => {
      const differences = await closedDifferences(path, cell);
      const [first] = differences;
      assert.ok(first !== undefined && first > 0, JSON.stringify(differences));
      assert.deepEqual(
        differences,
        differences.map(() => first),
      );
    });

for (const cell of closedCells)
  test(`call by need closed constant (${cell.shape}) costs the same on Wasm and native for each frontend`, async () => {
    const byPath = new Map<string, readonly number[]>();
    for (const path of paths) {
      const works: number[] = [];
      for (const count of cell.counts)
        for (const constant of [closedSubject, closedTwin])
          works.push(
            await completedWork(
              path,
              closedShapes[cell.shape](constant, count),
            ),
          );
      byPath.set(path.label, works);
    }
    assert.deepEqual(
      byPath.get("TS frontend to Wasm"),
      byPath.get("TS frontend to native"),
    );
    assert.deepEqual(
      byPath.get("Rust frontend Wasm"),
      byPath.get("Rust frontend native"),
    );
  });
