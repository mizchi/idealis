// Issue #183: where the bytes of modelt.finite-model artifacts go, and what
// the compact (v2) encoding and gzip change in size and load time.
//
//   just artifact-format-eval evals/runs/artifact-format/measure.json [baseline.wasm]
//
// With a baseline core (built from the parent commit), the v1 Wasm load is
// also timed there to show the cost of accepting both encodings.
// Conditions fixed before measuring: models and bounds below, 7 timed loads
// per form after 2 warm-ups, median reported. gzip is Node zlib level 6 and
// is reported for reference only (loaders do not decompress).
import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { gzipSync } from "node:zlib";
import { counterModel } from "../../../examples/counter-model.js";
import type {
  FiniteModel,
  Model,
} from "../../../packages/idealis/src/contracts.js";
import {
  compileFiniteModel,
  parseFiniteModel,
  stringifyFiniteModel,
} from "../../../packages/idealis/src/finite.js";
import { createPortableWasm } from "../../../packages/idealis/src/portable.js";
import { mutexModel } from "../usable/mutex.js";

interface MutexState {
  readonly owner: string | null;
  readonly waiting: readonly string[];
  readonly seen: readonly string[];
  readonly granted: readonly string[];
}
type MutexAction =
  | { readonly type: "acquire"; readonly id: string }
  | { readonly type: "release" };

/** The usable fifo-mutex with `clients` clients instead of three. */
const scaledMutex = (
  clients: number,
): Model<
  MutexState,
  MutexAction,
  { locked: boolean; granted: readonly string[] }
> => {
  const ids = "abcdefgh".slice(0, clients).split("");
  return {
    name: `fifo-mutex-${clients}`,
    initial: () => [
      {
        state: { owner: null, waiting: [], seen: [], granted: [] },
        observation: { locked: false, granted: [] },
      },
    ],
    key: (state) => JSON.stringify(state),
    actions: (state) => [
      { type: "release" },
      ...ids
        .filter((id) => !state.seen.includes(id))
        .map((id) => ({ type: "acquire" as const, id })),
    ],
    step: (state, action) => {
      const next: MutexState =
        action.type === "acquire"
          ? state.owner === null
            ? {
                ...state,
                owner: action.id,
                seen: [...state.seen, action.id],
                granted: [...state.granted, action.id],
              }
            : {
                ...state,
                seen: [...state.seen, action.id],
                waiting: [...state.waiting, action.id],
              }
          : {
              ...state,
              owner: state.waiting[0] ?? null,
              waiting: state.waiting.slice(1),
              granted:
                state.waiting[0] === undefined
                  ? state.granted
                  : [...state.granted, state.waiting[0]],
            };
      return [
        {
          state: next,
          observation: { locked: next.owner !== null, granted: next.granted },
        },
      ];
    },
  };
};

const ring: Model<number, number, number> = {
  name: "ring512",
  initial: () => [{ state: 0, observation: 0 }],
  key: String,
  actions: () => [1],
  step: (state) => [
    { state: (state + 1) % 512, observation: (state + 1) % 512 },
  ],
};

const models: readonly [Model<never, never, never>, number, number][] = [
  [mutexModel as never, 20, 2000],
  [counterModel as never, 20, 1000],
  [ring as never, 512, 512],
  [scaledMutex(5) as never, 100, 100_000],
  [scaledMutex(6) as never, 100, 100_000],
];

const median = (values: number[]) =>
  [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)] ?? 0;
const timed = (run: () => void) => {
  for (let i = 0; i < 2; i++) run();
  const samples: number[] = [];
  for (let i = 0; i < 7; i++) {
    const start = performance.now();
    run();
    samples.push(performance.now() - start);
  }
  return Number(median(samples).toFixed(3));
};

/** Bytes of minified v1 spent on each part of the graph. */
const breakdown = (model: FiniteModel, total: number) => {
  let keys = 0;
  let targets = 0;
  let actions = 0;
  let observations = 0;
  const distinct = new Set<string>();
  let references = 0;
  for (const entry of model.initial) {
    const observation = JSON.stringify(entry.observation);
    observations += observation.length;
    distinct.add(observation);
    references++;
  }
  for (const state of model.states) {
    keys += JSON.stringify(state.key).length;
    for (const edge of state.transitions) {
      const action = JSON.stringify(edge.action);
      const observation = JSON.stringify(edge.observation);
      actions += action.length;
      observations += observation.length;
      targets += JSON.stringify(edge.target).length;
      distinct.add(action);
      distinct.add(observation);
      references += 2;
    }
  }
  return {
    stateKeys: keys,
    edgeTargets: targets,
    actions,
    observations,
    structure: total - keys - targets - actions - observations,
    valueReferences: references,
    distinctValues: distinct.size,
  };
};

const output = process.argv[2];
const baselinePath = process.argv[3];
assert.ok(output, "usage: measure.js <output.json> [baseline.wasm]");
const core = await createPortableWasm(
  await readFile(
    "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
  ),
);
const baseline = baselinePath
  ? await createPortableWasm(await readFile(baselinePath))
  : undefined;
const wasmLoad = (target: typeof core, text: string) =>
  timed(() => {
    const loaded = target.request({
      version: 1,
      request: { kind: "load-model", model: JSON.parse(text) },
    });
    assert.equal(loaded.kind, "loaded");
    if (loaded.kind === "loaded")
      target.request({
        version: 1,
        request: { kind: "release-model", handle: loaded.handle },
      });
  });
const rows = [];
for (const [model, maxDepth, maxStates] of models) {
  const compiled = compileFiniteModel(model, { maxDepth, maxStates });
  assert.equal(compiled.status, "complete", model.name);
  assert.ok(compiled.model);
  const artifact = compiled.model;
  const text = {
    v1Pretty: JSON.stringify(artifact, null, 2),
    v1: stringifyFiniteModel(artifact),
    compact: stringifyFiniteModel(artifact, { encoding: "compact" }),
  };
  assert.deepEqual(parseFiniteModel(JSON.parse(text.compact)), artifact);
  const bytes = Object.fromEntries(
    Object.entries(text).map(([form, value]) => [
      form,
      {
        raw: Buffer.byteLength(value),
        gzip: gzipSync(value).length,
      },
    ]),
  );
  const load = Object.fromEntries(
    (["v1", "compact"] as const).map((form) => [
      form,
      {
        // JSON text → validated in-memory model in TS.
        tsParseMs: timed(() => parseFiniteModel(JSON.parse(text[form]))),
        // JSON text → prepared handle in the Rust/Wasm core (no TS check).
        wasmLoadMs: wasmLoad(core, text[form]),
        ...(baseline && form === "v1"
          ? { baselineWasmLoadMs: wasmLoad(baseline, text[form]) }
          : {}),
      },
    ]),
  );
  rows.push({
    model: artifact.name,
    states: compiled.states,
    edges: compiled.edges,
    bytes,
    v1Breakdown: breakdown(artifact, bytes.v1?.raw ?? 0),
    load,
  });
}
await mkdir(dirname(output), { recursive: true });
await writeFile(
  output,
  `${JSON.stringify(
    {
      format: "idealis.artifact-format-measure",
      version: 1,
      node: process.version,
      rows,
    },
    null,
    2,
  )}\n`,
);
for (const row of rows)
  console.log(
    `${row.model}: ${row.states} states, v1 pretty ${row.bytes.v1Pretty?.raw} / v1 ${row.bytes.v1?.raw} / compact ${row.bytes.compact?.raw} bytes; wasm load v1 ${row.load.v1?.wasmLoadMs} ms, compact ${row.load.compact?.wasmLoadMs} ms`,
  );
