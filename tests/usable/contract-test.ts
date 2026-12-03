import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { exerciseHost } from "../../evals/experiments/usable/scenario.js";
import { counterModel } from "../../examples/counter-model.js";
import { createCounter } from "../../examples/durable-counter.js";
import { checkConformance } from "../../packages/idealis/src/conformance.js";
import type { FiniteModelArtifact } from "../../packages/idealis/src/contracts.js";
import {
  checkFiniteHistory,
  compileFiniteModel,
  createFiniteModel,
} from "../../packages/idealis/src/finite.js";
import { createSimulationHost } from "../../packages/idealis/src/host.js";
import {
  checkFiniteConformance,
  checkFiniteHistories,
  coreDeletionCandidates,
  createPortableWasm,
  fromPortableValue,
  loadFiniteModel,
  toPortableTrace,
  toPortableValue,
  verifyHostTape,
} from "../../packages/idealis/src/portable.js";
import {
  deletionCandidates,
  shrinkCounterexample,
} from "../../packages/idealis/src/shrink.js";
import type { FiniteModelFixtures } from "../../scripts/finite-model-fixtures.js";

test("the same host tape replays in TS, Rust/Wasm and native Rust", async () => {
  const host = createSimulationHost({ seed: 3 });
  exerciseHost(host);
  const tape = host.trace();
  const core = await wasm();
  const expected = toPortableValue({
    clock: 10,
    running: true,
    storage: { counter: 1 },
    pending: [],
  });
  assert.deepEqual(verifyHostTape(core, tape), expected);
  const native = JSON.parse(
    execFileSync("crates/idealis-core/target/release/idealis-core", {
      input: JSON.stringify({
        version: 1,
        request: { kind: "replay-host", tape },
      }),
    }).toString(),
  );
  assert.deepEqual(native.snapshot, expected);
});

import {
  createMutexDriver,
  isMutexAction,
  loadMutex,
  mutexModel,
  mutexRegression,
} from "../../evals/experiments/usable/mutex.js";

const wasm = async () =>
  createPortableWasm(
    await readFile(
      "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
    ),
  );
test("the original upstream mutex regression fails before the fix and passes after it", async () => {
  const before = await loadMutex("before");
  const after = await loadMutex("after");
  const broken = await checkConformance(
    mutexModel,
    createMutexDriver(before),
    mutexRegression,
  );
  assert.equal(broken.status, "mismatch");
  assert.equal(
    (
      await checkConformance(
        mutexModel,
        createMutexDriver(after),
        mutexRegression,
      )
    ).status,
    "matched",
  );
  const core = await wasm();
  const shrunk = await shrinkCounterexample(
    mutexRegression,
    async (actions) => {
      const result = await checkConformance(
        mutexModel,
        createMutexDriver(before),
        actions,
      );
      return result.status === "mismatch"
        ? { status: "mismatch", signature: "stranded-mutex" }
        : { status: result.status };
    },
    {
      maxChecks: 100,
      candidates: (length) => coreDeletionCandidates(core, length),
    },
  );
  assert.equal(shrunk.status, "minimal");
  assert.equal(shrunk.actions.length, 4);
  assert.equal(
    (
      await checkConformance(
        mutexModel,
        createMutexDriver(after),
        shrunk.actions,
      )
    ).status,
    "matched",
  );
});

test("one finite artifact runs on TS, Rust/Wasm and Rust native", async () => {
  const compiled = compileFiniteModel(mutexModel, {
    maxDepth: 20,
    maxStates: 2000,
  });
  assert.ok(compiled.model);
  const model = createFiniteModel(compiled.model);
  const core = await wasm();
  const histories = [];
  for (const revision of ["before", "after"] as const) {
    const factory = await loadMutex(revision);
    const original = await checkConformance(
      mutexModel,
      createMutexDriver(factory),
      mutexRegression,
    );
    const trace = toPortableTrace(original.trace);
    histories.push(trace);
    const driver = createMutexDriver(factory);
    const portable = await checkFiniteConformance(
      core,
      compiled.model,
      {
        reset: async () => toPortableValue(await driver.reset()),
        step: async (value) => {
          const action = fromPortableValue(value);
          assert.ok(isMutexAction(action));
          return toPortableValue(await driver.step(action));
        },
        dispose: () => driver.dispose?.(),
      },
      mutexRegression.map(toPortableValue),
    );
    assert.equal(portable.status, original.status);
    assert.deepEqual(
      checkFiniteHistories(core, compiled.model, [trace])[0],
      await checkFiniteHistory(model, trace),
    );
  }
  const command = {
    version: 1,
    request: { kind: "check-finite", model: compiled.model, traces: histories },
  };
  const native = JSON.parse(
    execFileSync("crates/idealis-core/target/release/idealis-core", {
      input: JSON.stringify(command),
    }).toString(),
  );
  assert.deepEqual(
    native.results,
    checkFiniteHistories(core, compiled.model, histories),
  );
});

test("shared shrinking candidates and counter artifact preserve existing verdicts", async () => {
  const core = await wasm();
  for (let length = 0; length < 33; length++)
    assert.deepEqual(
      coreDeletionCandidates(core, length),
      deletionCandidates(length),
    );
  const compiled = compileFiniteModel(counterModel, {
    maxDepth: 20,
    maxStates: 1000,
  });
  assert.ok(compiled.model);
  const actions = [
    { type: "add", id: "a", amount: 1 },
    { type: "crash" },
    { type: "restart" },
  ] as const;
  for (const persist of [true, false]) {
    const original = await checkConformance(
      counterModel,
      createCounter({ persist }),
      actions,
    );
    const trace = toPortableTrace(original.trace);
    assert.deepEqual(
      checkFiniteHistories(core, compiled.model, [trace])[0],
      await checkFiniteHistory(createFiniteModel(compiled.model), trace),
    );
  }
});

test("the Wasm core gives expanded and compact artifacts the same verdicts", async () => {
  const core = await wasm();
  const cases = JSON.parse(
    await readFile("fixtures/finite-model/cases.json", "utf8"),
  ) as FiniteModelFixtures;
  for (const entry of cases.models) {
    const traces = entry.histories.map((history) => history.trace);
    const verdicts = await Promise.all(
      [entry.expanded, entry.compact].map(async (file) => {
        const artifact = JSON.parse(
          await readFile(`fixtures/finite-model/${file}`, "utf8"),
        ) as FiniteModelArtifact;
        const loaded = loadFiniteModel(core, artifact);
        const results = loaded.checkHistories(traces);
        loaded.release();
        assert.deepEqual(checkFiniteHistories(core, artifact, traces), results);
        assert.deepEqual(
          results.map((result) => result.status),
          entry.histories.map((history) => history.status),
        );
        return results;
      }),
    );
    assert.deepEqual(verdicts[1], verdicts[0], entry.name);
  }
});

test("idealis meta maps files to model names without compiling", async () => {
  const directory = await mkdtemp(join(tmpdir(), "idealis-meta-"));
  const cli = "dist/packages/idealis/cli/idealis.js";
  const run = (...args: string[]) =>
    spawnSync(process.execPath, [cli, "meta", ...args], { encoding: "utf8" });
  try {
    await writeFile(
      join(directory, "lock.ts"),
      'export const meta = { name: "fifo-mutex", clause: "4.2" } as const;\nthrow new Error("executed");\n',
    );
    await writeFile(
      join(directory, "plain.mjs"),
      'export const model = { name: "plain-model", initial: () => [], actions: () => [], step: () => [], key: String };\n',
    );
    const artifact = join(directory, "artifact.json");
    await writeFile(
      artifact,
      await readFile("fixtures/finite-model/branching.compact.json", "utf8"),
    );
    const listed = run(join(directory, "lock.ts"), artifact);
    assert.equal(listed.status, 0, listed.stderr);
    assert.deepEqual(JSON.parse(listed.stdout), [
      {
        file: join(directory, "lock.ts"),
        via: "static",
        meta: { name: "fifo-mutex", clause: "4.2" },
      },
      {
        file: artifact,
        via: "artifact",
        meta: { name: 'branching "labels" ✓' },
      },
    ]);
    const missing = run(join(directory, "plain.mjs"));
    assert.equal(missing.status, 1);
    assert.match(missing.stderr, /no static model metadata/);
    const imported = run("--import", join(directory, "plain.mjs"));
    assert.equal(imported.status, 0, imported.stderr);
    assert.deepEqual(JSON.parse(imported.stdout), [
      {
        file: join(directory, "plain.mjs"),
        via: "import",
        meta: { name: "plain-model" },
      },
    ]);
  } finally {
    await rm(directory, { recursive: true });
  }
});
