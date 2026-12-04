import type {
  ParserKind,
  PlaygroundRequest,
  TlaCheckRequest,
} from "./engine.js";

export type RtlaMode = ParserKind | "check";
export type Mode = RtlaMode | "ralloy";

export type Example = {
  readonly id: string;
  readonly title: string;
  readonly guide: string;
  readonly request: PlaygroundRequest;
};

const counter = `---- MODULE Counter ----
EXTENDS Naturals
VARIABLE count

Init == count = 0
Next == count' = (count + 1) % 4
Nonnegative == count >= 0
BelowThree == count < 3
====
`;
const counterConfig = "INIT Init\nNEXT Next\nINVARIANT BelowThree";
const safeConfig = "INIT Init\nNEXT Next\nINVARIANT Nonnegative";
const checkerBounds = { maxDepth: 100, maxStates: 1000, maxWork: 100000 };

const model = (
  source: string,
  config: string,
  bounds: TlaCheckRequest["bounds"] = checkerBounds,
): TlaCheckRequest => ({
  engine: "rtla",
  kind: "check",
  source,
  config,
  bounds,
});

const parse = (kind: ParserKind, source: string): PlaygroundRequest => ({
  engine: "rtla",
  kind,
  source,
});

const graph = `sig Node { edge: set Node }

fact { no iden & edge }

pred HasEdge { some edge }
FindEdge: run HasEdge for 2 but exactly 2 Node, 0 Int

assert Acyclic { no iden & ^edge }
FindCycle: check Acyclic for 2 but exactly 2 Node, 0 Int
OnlyOneNode: check Acyclic for 1 but exactly 1 Node, 0 Int
EdgeWithOneNode: run HasEdge for 1 but exactly 1 Node, 0 Int
`;

const alloy = (
  source: string,
  command = 0,
  maxWork = 100000,
  action: "analyze" | "outline" = "analyze",
): PlaygroundRequest => ({
  engine: "ralloy",
  ...(action === "outline" ? { action } : {}),
  source,
  command,
  maxWork,
});

export const examples: Readonly<
  Record<Mode, readonly [Example, ...Example[]]>
> = {
  check: [
    {
      id: "tla-counterexample",
      title: "Counter · Invariant violation",
      guide:
        "Run to see BelowThree fail at count = 3. Change the invariant to Nonnegative to check the same four states successfully.",
      request: model(counter, counterConfig),
    },
    {
      id: "tla-complete",
      title: "Counter · Complete exploration",
      guide:
        "The counter loops through four states, and Nonnegative holds in each. Set Max states to 2 to stop exploration early.",
      request: model(counter, safeConfig),
    },
    {
      id: "tla-bounded",
      title: "Counter · State limit",
      guide:
        "With Max states set to 2, exploration stops before all four states are visited. Raise it to 10 and run again.",
      request: model(counter, safeConfig, { ...checkerBounds, maxStates: 2 }),
    },
    {
      id: "tla-deadlock",
      title: "One-shot process · Deadlock",
      guide:
        "The process reaches phase = 1 with no enabled successor. Add CHECK_DEADLOCK FALSE to the TLC config to explore these same states without checking for deadlocks.",
      request: model(
        `---- MODULE OneShot ----
VARIABLE phase

Init == phase = 0
Next == /\\ phase = 0
        /\\ phase' = 1
====
`,
        "INIT Init\nNEXT Next",
      ),
    },
    {
      id: "tla-liveness",
      title: "Stuttering · Liveness and fairness",
      guide:
        "The process can stutter at x = 0 forever. Append /\\ WF_x(Next) to Spec to add weak fairness and check EventuallyOne again.",
      request: model(
        `---- MODULE Stuttering ----
VARIABLE x

Init == x = 0
Next == x' = 1
Spec == Init /\\ [][Next]_x
EventuallyOne == <> (x = 1)
====
`,
        "SPECIFICATION Spec\nPROPERTY EventuallyOne",
      ),
    },
    {
      id: "tla-empty",
      title: "Counter · No initial states",
      guide:
        "Init is FALSE, so exploration starts with no states. Set Init to count = 0 and check Nonnegative again.",
      request: model(
        counter.replace("Init == count = 0", "Init == FALSE"),
        safeConfig,
      ),
    },
  ],
  module: [
    {
      id: "parse-module",
      title: "Module · Variables and definitions",
      guide:
        "Parse the module to find its declared variable and operator definitions. Add AtZero == count = 0 and look for it in Definitions.",
      request: parse("module", counter),
    },
  ],
  expression: [
    {
      id: "parse-expression",
      title: "Expression · Unicode quantifier",
      guide:
        "Parse a universal quantifier over a finite set. Change ∀ to ∃ and compare the root expression.",
      request: parse("expression", "∀ i ∈ {1, 2}: i ≤ 2"),
    },
    {
      id: "parse-diagnostic",
      title: "Expression · Syntax diagnostic",
      guide:
        "The parser marks the chained equality. Try 1 = 2 and compare the result.",
      request: parse("expression", "1 = 2 = 3"),
    },
  ],
  config: [
    {
      id: "parse-config",
      title: "TLC config · Init, Next, and invariant",
      guide:
        "Parse the config to see the selected predicates. Change BelowThree to Nonnegative and check the Invariants field.",
      request: parse("config", counterConfig),
    },
  ],
  ralloy: [
    {
      id: "alloy-instance",
      title: "Graph · Find an instance",
      guide:
        "Command 0 finds a graph with an edge. Change the command index to 1 to look for a cycle in the same scope.",
      request: alloy(graph),
    },
    {
      id: "alloy-counterexample",
      title: "Graph · Find a counterexample",
      guide:
        "Command 1 finds a two-node cycle that violates Acyclic. Try command 2, which checks Acyclic with only one node.",
      request: alloy(graph, 1),
    },
    {
      id: "alloy-scope",
      title: "Graph · No counterexample in scope",
      guide:
        "With exactly one node and self-loops disallowed, command 2 finds no cycle. Compare with the two-node scope in command 1.",
      request: alloy(graph, 2),
    },
    {
      id: "alloy-no-instance",
      title: "Graph · No satisfying instance",
      guide:
        "Command 3 asks for an edge with only one node, but the fact forbids self-loops. Command 0 allows two nodes.",
      request: alloy(graph, 3),
    },
    {
      id: "alloy-budget",
      title: "Graph · Work limit",
      guide:
        "A work budget of 0 stops the search before a verdict. Raise it to 100000 and run the same command again.",
      request: alloy(graph, 0, 0),
    },
    {
      id: "alloy-temporal",
      title: "Traffic light · Temporal trace",
      guide:
        "The light starts red and changes color at every step. Inspect the counterexample trace and find the step it loops back to.",
      request: alloy(
        `abstract sig Color {}
one sig Red, Green extends Color {}
one sig Light { var color: one Color }

fact { Light.color = Red }
fact { always { Light.color' != Light.color } }

StaysRed: check { always { Light.color = Red } } for 3 but 4 steps
`,
        0,
        1000000,
      ),
    },
    {
      id: "alloy-outline",
      title: "Pixels · A check that tests nothing",
      guide:
        "Outline draws each command, the preds it calls and the signatures they use. The fact NoBlue makes the premise of NoBlueWithoutRed impossible, so the check passes without testing anything. Delete the fact and outline again.",
      request: alloy(
        `abstract sig Color {}
one sig Red, Blue extends Color {}
sig Pixel { color: one Color }

fact NoBlue { no color.Blue }
pred hasBlue { some color.Blue }
pred painted { some Pixel }

assert NoBlueWithoutRed { hasBlue implies some color.Red }
NoBlueWithoutRed: check NoBlueWithoutRed for 3 but 0 Int
Painted: run painted for 3 but 0 Int
`,
        0,
        100000,
        "outline",
      ),
    },
  ],
};

export const exampleGroups = [
  { label: "TLA+ models", entries: examples.check },
  {
    label: "TLA+ syntax",
    entries: [...examples.module, ...examples.expression, ...examples.config],
  },
  { label: "Alloy", entries: examples.ralloy },
];
