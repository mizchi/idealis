// Shared finite-model fixtures: the same graph in the expanded (v1) and
// compact (v2) encodings, plus histories with the TS checker's verdicts.
// Rust (crates/idealis-core/tests/finite_encodings.rs), Go
// (adapters/go/encoding_test.go) and TS (tests/finite-artifact-contract.ts)
// load both files and must agree on graph and verdicts.
//
//   just finite-fixtures                               # write
//   node dist/scripts/finite-model-fixtures.js --check  # compare
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { counterModel } from "../examples/counter-model.js";
import type {
  FiniteModel,
  Model,
  PortableTrace,
  PortableValue,
} from "../packages/idealis/src/contracts.js";
import {
  checkFiniteHistory,
  compileFiniteModel,
  createFiniteModel,
  stringifyFiniteModel,
} from "../packages/idealis/src/finite.js";

export interface FiniteModelFixtures {
  readonly format: "idealis.finite-model-fixtures";
  readonly version: 1;
  readonly models: readonly {
    readonly name: string;
    readonly expanded: string;
    readonly compact: string;
    readonly states: number;
    readonly edges: number;
    readonly histories: readonly {
      readonly trace: PortableTrace;
      readonly status: "matched" | "mismatch" | "invalid";
    }[];
  }[];
}

/** Several initial states, nondeterminism, labels and escaped keys. */
const branching: Model<number, string, string | number> = {
  name: 'branching "labels" ✓',
  initial: () => [
    { state: 0, observation: "start" },
    { state: 1, observation: "start" },
  ],
  key: (state) => `s${state}\n"${"✓".repeat(state % 2)}"`,
  actions: (state) => (state < 4 ? ["inc", "fork"] : ["reset"]),
  step: (state, action) =>
    action === "inc"
      ? [{ state: state + 1, observation: state + 1 }]
      : action === "fork"
        ? [
            { state: state + 2, observation: "forked" },
            { state, observation: "forked" },
          ]
        : [{ state: 0, observation: "start" }],
  invariants: [
    { name: "below-five", check: (state) => state < 5 },
    { name: "even", check: (state) => state % 2 === 0 },
  ],
};

const compiled = (model: Model<never, never, never>): FiniteModel => {
  const result = compileFiniteModel(model, { maxDepth: 64, maxStates: 1000 });
  if (!result.model) throw new Error(`${model.name}: ${result.status}`);
  return result.model;
};

const histories = (model: FiniteModel) => {
  const runtime = createFiniteModel(model);
  const traces: PortableTrace[] = [];
  let seed = 7;
  const next = (n: number) => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return seed % n;
  };
  for (let index = 0; index < 6; index++) {
    const initial = runtime.initial();
    const start = initial[next(initial.length)];
    if (!start) throw new Error("no initial state");
    let state = start.state;
    const steps: { action: PortableValue; observation: PortableValue }[] = [];
    for (let length = 0; length < 2 + index; length++) {
      const actions = runtime.actions(state);
      const action = actions[next(actions.length)];
      if (!action) break;
      const successors = runtime.step(state, action);
      const successor = successors[next(successors.length)];
      if (!successor) break;
      steps.push({ action, observation: successor.observation });
      state = successor.state;
    }
    // Odd traces: corrupt the last observation so the verdict differs.
    const last = steps.at(-1);
    if (index % 2 === 1 && last)
      steps[steps.length - 1] = {
        ...last,
        observation: { type: "string", value: "unexpected" },
      };
    traces.push({
      format: "modelt.portable-trace",
      version: 1,
      model: model.name,
      initial: start.observation,
      steps,
    });
  }
  return traces;
};

const cliSpecs = "crates/idealis-cli/tests/specs/stdio-driver";

/** Repository path → exact text of every shared fixture. */
export const buildFiniteModelFixtures = async (): Promise<
  Record<string, string>
> => {
  const files: Record<string, string> = {};
  const models: FiniteModelFixtures["models"][number][] = [];
  for (const [file, model] of [
    ["durable-counter", compiled(counterModel as never)],
    ["branching", compiled(branching as never)],
  ] as const) {
    const expanded = `${file}.v1.json`;
    const compact = `${file}.compact.json`;
    files[`fixtures/finite-model/${expanded}`] =
      `${stringifyFiniteModel(model)}\n`;
    files[`fixtures/finite-model/${compact}`] =
      `${stringifyFiniteModel(model, { encoding: "compact" })}\n`;
    models.push({
      name: model.name,
      expanded,
      compact,
      states: model.states.length,
      edges: model.states.reduce((n, s) => n + s.transitions.length, 0),
      histories: await Promise.all(
        histories(model).map(async (trace) => ({
          trace,
          status: (await checkFiniteHistory(createFiniteModel(model), trace))
            .status,
        })),
      ),
    });
  }
  // The drive CLI runs the same Perl drivers against both encodings.
  for (const name of ["counter", "coin"])
    files[`${cliSpecs}/${name}.compact.json`] = `${stringifyFiniteModel(
      JSON.parse(await readFile(`${cliSpecs}/${name}.json`, "utf8")),
      { encoding: "compact" },
    )}\n`;
  files["fixtures/finite-model/cases.json"] = `${JSON.stringify(
    {
      format: "idealis.finite-model-fixtures",
      version: 1,
      models,
    } satisfies FiniteModelFixtures,
    null,
    1,
  )}\n`;
  return files;
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const check = process.argv.includes("--check");
  const stale: string[] = [];
  for (const [path, text] of Object.entries(await buildFiniteModelFixtures())) {
    if (!check) await writeFile(path, text);
    else if ((await readFile(path, "utf8").catch(() => "")) !== text)
      stale.push(path);
  }
  if (stale.length > 0) {
    console.error(`Stale fixtures: ${stale.join(", ")}`);
    process.exit(1);
  }
}
