import { readFile } from "node:fs/promises";
import { beforeAll, expect, test } from "vite-plus/test";
import {
  createEngine,
  runTlaModel,
  type Engine,
  type PlaygroundRequest,
  type TlaCheckRequest,
} from "../../tools/idealis-playground/engine.js";
import { exampleGroups } from "../../tools/idealis-playground/examples.js";
import {
  buildOutlineGraph,
  orderLayers,
} from "../../tools/idealis-playground/outline-graph.js";

const load = async (engine: Engine) =>
  createEngine(
    engine,
    await readFile(
      `crates/${engine}/target/wasm32-unknown-unknown/release/${engine}.wasm`,
    ),
  );

let rtla: Awaited<ReturnType<typeof load>>;
let ralloy: Awaited<ReturnType<typeof load>>;
let checker: Uint8Array;
beforeAll(async () => {
  [rtla, ralloy, checker] = await Promise.all([
    load("rtla"),
    load("ralloy"),
    readFile(
      "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
    ),
  ]);
});

const learningExamples = exampleGroups.flatMap(({ entries }) => entries);
const expectedVerdicts: Readonly<Record<string, string>> = {
  "tla-counterexample": "invariant-violation",
  "tla-complete": "complete",
  "tla-bounded": "bounded",
  "tla-deadlock": "deadlock",
  "tla-liveness": "liveness-violation",
  "tla-empty": "empty",
  "parse-module": "parsed",
  "parse-expression": "parsed",
  "parse-diagnostic": "syntax",
  "parse-config": "parsed",
  "alloy-instance": "instance",
  "alloy-counterexample": "counterexample",
  "alloy-scope": "no-counterexample",
  "alloy-no-instance": "no-instance",
  "alloy-budget": "unknown",
  "alloy-temporal": "counterexample",
  "alloy-outline": "suspect",
};

const runExample = (request: PlaygroundRequest) => {
  if (request.engine === "ralloy") return ralloy(request);
  if (request.kind === "check") return runTlaModel(checker, request);
  return rtla(request);
};

test("the examples list covers each expected outcome and uses unique IDs", () => {
  expect(learningExamples.map(({ id }) => id).sort()).toEqual(
    Object.keys(expectedVerdicts).sort(),
  );
});

test.each(learningExamples)(
  "$id produces its teaching outcome",
  async ({ id, request }) => {
    expect((await runExample(request)).status).toBe(expectedVerdicts[id]);
  },
);

test("the TLA+ deadlock and fairness exercises demonstrate their advertised changes", async () => {
  const model = (id: string) => {
    const request = learningExamples.find(
      (example) => example.id === id,
    )?.request;
    if (request?.engine !== "rtla" || request.kind !== "check")
      throw new Error(`Missing TLA+ example ${id}`);
    return request;
  };
  const deadlock = model("tla-deadlock");
  expect(
    await runExample({
      ...deadlock,
      config: `${deadlock.config}\nCHECK_DEADLOCK FALSE`,
    }),
  ).toMatchObject({ status: "complete", output: { states: 2 } });

  const liveness = model("tla-liveness");
  expect(
    await runExample({
      ...liveness,
      source: liveness.source.replace(
        "Spec == Init /\\ [][Next]_x",
        "Spec == Init /\\ [][Next]_x /\\ WF_x(Next)",
      ),
    }),
  ).toMatchObject({ status: "complete" });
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

const counter: TlaCheckRequest = {
  engine: "rtla",
  kind: "check",
  source: `---- MODULE Counter ----
EXTENDS Naturals
VARIABLE count
Init == count = 0
Next == count' = (count + 1) % 4
Nonnegative == count >= 0
BelowThree == count < 3
====`,
  config: "INIT Init\nNEXT Next\nINVARIANT BelowThree",
  bounds: { maxDepth: 40, maxStates: 100, maxWork: 10_000 },
};

test("the TLA+ checker returns a counterexample trace", async () => {
  expect(await runTlaModel(checker, counter)).toMatchObject({
    status: "invariant-violation",
    output: {
      violation: {
        name: "BelowThree",
        trace: ["0", "1", "2", "3"].map((value) => ({
          values: [{ type: "int", value }],
        })),
      },
    },
  });
});

test("the TLA+ checker distinguishes complete, bounded, empty, and error", async () => {
  const safe = {
    ...counter,
    config: counter.config.replace("BelowThree", "Nonnegative"),
  };
  expect(await runTlaModel(checker, safe)).toMatchObject({
    status: "complete",
    output: { states: 4, violation: null },
  });
  expect(
    await runTlaModel(checker, {
      ...safe,
      bounds: { ...safe.bounds, maxStates: 1 },
    }),
  ).toMatchObject({ status: "bounded", output: { reason: "states" } });
  expect(
    await runTlaModel(checker, {
      ...safe,
      source: safe.source.replace("Init == count = 0", "Init == FALSE"),
    }),
  ).toMatchObject({ status: "empty", output: { states: 0, violation: null } });
  expect(
    await runTlaModel(checker, { ...safe, config: "INIT Missing\nNEXT Next" }),
  ).toMatchObject({
    status: "error",
    output: { message: expect.stringContaining("Missing") },
  });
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

const outlineSource = `sig Node { succ: lone Node }
one sig Switch {}
abstract sig Color {}
one sig Red, Green extends Color {}
pred enabled { some Switch }
pred colored { some Color }
assert Vacuous { not enabled implies some Node }
assert Unused { some Node }
check Vacuous for 2 but 0 Int
run colored for 2 but 0 Int
Block: run { some succ } for 2 but 0 Int
`;

test("ralloy outlines a model and lints it in one request", () => {
  const result = ralloy({
    engine: "ralloy",
    action: "outline",
    source: outlineSource,
    command: 0,
    maxWork: 100000,
  });
  expect(result).toMatchObject({ kind: "alloy-outline", status: "suspect" });
  if (result.kind !== "alloy-outline") throw new Error("expected an outline");
  const rules = result.output.lint.findings.map(
    (finding) => `${finding.rule}:${finding.subject}`,
  );
  expect(rules.sort()).toEqual([
    "unchecked-assertion:Unused",
    "vacuous-premise:command-0",
  ]);
});

test("the outline graph folds a checked assertion into its command and atoms into their parent", () => {
  const result = ralloy({
    engine: "ralloy",
    action: "outline",
    source: outlineSource,
    command: 0,
    maxWork: 100000,
  });
  if (result.kind !== "alloy-outline") throw new Error("expected an outline");
  const graph = buildOutlineGraph(result.output.outline, result.output.lint);
  const edge = (from: string, to: string) =>
    graph.edges.some((e) => e.from === from && e.to === to);
  const node = (id: string) => graph.nodes.find((n) => n.id === id);

  expect(node("command:command-0")).toMatchObject({
    label: "Vacuous",
    assertion: "Vacuous",
    severity: "suspect",
  });
  expect(edge("command:command-0", "predicate:enabled")).toBe(true);
  expect(edge("predicate:enabled", "signature:Switch")).toBe(true);
  expect(edge("command:command-1", "predicate:colored")).toBe(true);
  expect(edge("command:Block", "signature:Node")).toBe(true);
  // An unchecked assertion keeps its own node in the first column.
  expect(node("assertion:Unused")).toMatchObject({
    layer: 0,
    severity: "warn",
  });
  // Red and Green are folded into Color.
  expect(node("signature:Color")).toMatchObject({ atoms: 2 });
  expect(node("signature:Red")).toBeUndefined();
  const last = Math.max(...graph.nodes.map((n) => n.layer));
  expect(
    graph.nodes
      .filter((n) => n.kind === "signature")
      .every((n) => n.layer === last),
  ).toBe(true);
});

test("layer ordering finds a crossing-free order when one exists", () => {
  const node = (id: string, layer: number) => ({
    id,
    kind: "predicate" as const,
    label: id,
    layer,
  });
  const graph = {
    nodes: [
      node("a", 0),
      node("b", 0),
      node("p", 1),
      node("q", 1),
      node("x", 2),
      node("y", 2),
    ],
    edges: [
      { from: "a", to: "q" },
      { from: "b", to: "p" },
      { from: "p", to: "x" },
      { from: "q", to: "y" },
    ],
  };
  const layers = orderLayers(graph);
  const position = new Map(
    layers.flatMap((layer) => layer.map((n, i) => [n.id, i] as const)),
  );
  const crossings = graph.edges.filter((e) =>
    graph.edges.some(
      (f) =>
        e !== f &&
        (position.get(e.from)! - position.get(f.from)!) *
          (position.get(e.to)! - position.get(f.to)!) <
          0,
    ),
  );
  expect(crossings).toEqual([]);
});
