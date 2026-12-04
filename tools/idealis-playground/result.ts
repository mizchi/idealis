import type {
  PortableValue,
  SafetyResult,
} from "../../packages/idealis/src/contracts.js";
import { isRecord } from "../../packages/idealis/src/trace.js";
import type { PlaygroundResult } from "./engine.js";
import { buildOutlineGraph } from "./outline-graph.js";
import { renderOutlineGraph } from "./outline-view.js";

type Fact = readonly [label: string, value: string];
type Table = {
  readonly title: string;
  readonly columns: readonly string[];
  readonly rows: readonly (readonly string[])[];
};
type Report = {
  readonly label: string;
  readonly summary?: string;
  readonly facts?: readonly Fact[];
  readonly tables?: readonly Table[];
  readonly note?: string;
};

const record = (value: unknown) => (isRecord(value) ? value : {});
const list = (value: unknown): readonly unknown[] =>
  Array.isArray(value) ? value : [];
const strings = (value: unknown) =>
  list(value).filter((item): item is string => typeof item === "string");
const text = (value: unknown) =>
  typeof value === "string" || typeof value === "number" ? String(value) : "";
const names = (value: unknown) =>
  list(value)
    .map((item) => text(record(item).name))
    .filter(Boolean)
    .join(", ");

const formatValue = (value: PortableValue): string => {
  switch (value.type) {
    case "null":
      return "null";
    case "bool":
      return value.value ? "TRUE" : "FALSE";
    case "string":
      return JSON.stringify(value.value);
    case "list":
      return `⟨${value.value.map(formatValue).join(", ")}⟩`;
    case "set":
      return `{${value.value.map(formatValue).join(", ")}}`;
    case "record":
      return `[${value.value.map(([key, entry]) => `${key} ↦ ${formatValue(entry)}`).join(", ")}]`;
    case "map":
      return `[${value.value.map(([key, entry]) => `${formatValue(key)} ↦ ${formatValue(entry)}`).join(", ")}]`;
    default:
      return value.value;
  }
};

const boundReasons = {
  depth: "The depth limit was reached before exploration finished.",
  states: "The state limit was reached before exploration finished.",
  work: "The work limit was reached before exploration finished.",
  temporal:
    "The temporal search limit was reached before exploration finished.",
  evaluation: "Evaluation reached its limit before exploration finished.",
};

const describeCheck = (
  result: SafetyResult,
  variables: readonly string[],
): Report => {
  const name = result.violation?.name;
  const verdicts = {
    complete: [
      "Exploration complete",
      "All reachable states were explored under this configuration.",
    ],
    bounded: [
      "Exploration limited",
      result.reason
        ? boundReasons[result.reason]
        : "Exploration stopped at a limit.",
    ],
    empty: [
      "No initial states",
      "The initial-state predicate produced no states to explore.",
    ],
    "invariant-violation": [
      "Invariant violated",
      `${name} failed in a reachable state.`,
    ],
    "property-violation": [
      "Property violated",
      `${name} failed along the behavior below.`,
    ],
    "liveness-violation": [
      "Liveness violated",
      `${name} failed along the repeating behavior below.`,
    ],
    deadlock: ["Deadlock found", "A reachable state has no enabled successor."],
    "assumption-violation": [
      "Assumption violated",
      `${name} failed under this configuration.`,
    ],
  } satisfies Record<SafetyResult["status"], readonly [string, string]>;
  const [label, summary] = verdicts[result.status];
  const trace = result.violation?.trace ?? [];
  const loopStart = result.violation?.loopStart;
  return {
    label,
    summary,
    facts: [
      ["States explored", String(result.states)],
      ["Depth reached", String(result.depth)],
      ["Work used", String(result.work)],
    ],
    ...(trace.length
      ? {
          tables: [
            {
              title: "Counterexample trace",
              columns: ["Step", "Action", "State"],
              rows: trace.map(({ action, values }, index) => [
                String(index + 1),
                action ?? "Initial state",
                values
                  .map(
                    (value, slot) =>
                      `${variables[slot] ?? `Value ${slot + 1}`} = ${formatValue(value)}`,
                  )
                  .join("\n") || "No variables",
              ]),
            },
          ],
        }
      : {}),
    ...(loopStart === undefined
      ? {}
      : {
          note: `The trace loops back to step ${loopStart + 1} via ${result.violation?.loopAction}.`,
        }),
  };
};

const relation = (value: unknown) =>
  list(value)
    .map((tuple) => {
      const atoms = strings(tuple);
      return atoms.length === 2 ? atoms.join(" → ") : `(${atoms.join(", ")})`;
    })
    .join("\n") || "Empty";

const describeAlloy = (
  status: string,
  output: Record<string, unknown>,
): Report => {
  const command = record(output.command);
  const scope = record(command.scope);
  const stats = record(output.stats);
  const name = [text(command.kind), text(command.label)]
    .filter(Boolean)
    .join(" ");
  const verdicts: Readonly<Record<string, readonly [string, string]>> = {
    instance: [
      "Instance found",
      "The model has a satisfying instance within this scope.",
    ],
    counterexample: [
      "Counterexample found",
      "An instance within this scope violates the assertion.",
    ],
    "no-instance": [
      "No instance found",
      command.kind === "check"
        ? "No instance satisfies the model facts within this scope."
        : "No instance satisfies the command within this scope.",
    ],
    "no-counterexample": [
      "No counterexample found",
      "No instance within this scope violates the assertion.",
    ],
    unknown: [
      "Work limit reached",
      "The search stopped before a verdict was available.",
    ],
  };
  const [label, summary] = verdicts[status] ?? ["Analysis finished", ""];
  const signatureScopes = list(scope.signatures).map((bound) => {
    const { name, exact, maximum } = record(bound);
    return `${text(name)} ${exact === true ? "=" : "≤"} ${text(maximum)}`;
  });
  if (typeof scope.integerBitwidth === "number")
    signatureScopes.push(`Int ${scope.integerBitwidth}-bit`);
  if (typeof scope.steps === "number")
    signatureScopes.push(`${scope.steps} steps`);

  const instance = record(output.instance);
  const signatureRows = Object.entries(record(instance.signatures)).map(
    ([key, value]) => [key, strings(value).join(", ") || "Empty"],
  );
  const relationRows = Object.entries(record(instance.fields)).map(
    ([key, value]) => [key, relation(value)],
  );
  const traceRows = list(instance.trace).map((state, index) => [
    String(index + 1),
    Object.entries(record(state))
      .map(([field, value]) => `${field}\n${relation(value)}`)
      .join("\n\n") || "No variable relations",
  ]);

  return {
    label,
    summary,
    facts: [
      ["Command", name],
      ["Scope", signatureScopes.join(" · ")],
      ["Work used", text(stats.work)],
    ],
    tables: [
      {
        title: "Signatures",
        columns: ["Signature", "Atoms"],
        rows: signatureRows,
      },
      {
        title: "Relations",
        columns: ["Relation", "Tuples"],
        rows: relationRows,
      },
      {
        title: "Temporal trace",
        columns: ["Step", "Variable relations"],
        rows: traceRows,
      },
    ].filter(({ rows }) => rows.length > 0),
    ...(typeof instance.back === "number"
      ? { note: `The trace loops back to step ${instance.back + 1}.` }
      : {}),
  };
};

const outlineLabels = {
  suspect: [
    "Checks that test nothing",
    "A check holds without testing its conclusion because no structure satisfies its premise.",
  ],
  unknown: [
    "Premises undecided",
    "The work budget ran out before a premise was decided. Raise the budget; an undecided premise is not a pass.",
  ],
  warn: [
    "Unused declarations",
    "Some declarations are never used by a check, a fact or another declaration.",
  ],
  clean: [
    "No findings",
    "Every check has a satisfiable premise and every declaration is used.",
  ],
} as const;

const describe = (result: PlaygroundResult): Report => {
  if (result.kind === "alloy-outline") {
    const { outline, lint } = result.output;
    const [label, summary] = outlineLabels[result.status];
    return {
      label,
      summary,
      facts: [
        ["Commands", String(outline.commands.length)],
        ["Findings", String(lint.findings.length)],
        ["Work", String(lint.stats.work)],
      ],
      tables: [
        {
          title: "Findings",
          columns: ["Severity", "Rule", "Subject"],
          rows: lint.findings.map((f) => [f.severity, f.rule, f.subject]),
        },
      ],
    };
  }
  const { kind, status, output } = result;
  switch (kind) {
    case "check":
      return describeCheck(output, result.variables);
    case "alloy":
      return describeAlloy(status, output);
    case "module":
      return {
        label: "Module parsed",
        facts: [
          ["Module", text(output.name)],
          ["Extends", strings(output.extends).join(", ")],
          ["Variables", names(output.variables)],
          ["Definitions", names(output.definitions)],
        ],
      };
    case "config":
      return {
        label: "Config parsed",
        facts: [
          ["Init", text(output.init)],
          ["Next", text(output.next)],
          ["Specification", text(output.specification)],
          ["Invariants", strings(output.invariants).join(", ")],
          ["Properties", strings(output.properties).join(", ")],
          ["Check deadlocks", output.checkDeadlock === true ? "On" : "Off"],
        ],
      };
    case "expression": {
      const root = text(output.kind);
      const quantifiers: Readonly<Record<string, string>> = {
        Forall: "Universal quantifier",
        Exists: "Existential quantifier",
      };
      return {
        label: "Expression parsed",
        facts: [
          [
            "Root expression",
            quantifiers[root] ?? root.replace(/([a-z])([A-Z])/g, "$1 $2"),
          ],
        ],
      };
    }
    case "error": {
      const location = record(output.location);
      const line = text(location.line);
      const column = text(location.column);
      return {
        label:
          status === "syntax"
            ? "Syntax error"
            : status === "unsupported"
              ? "Unsupported input"
              : "Run failed",
        summary: text(output.message),
        facts:
          line && column
            ? [["Location", `Line ${line}, column ${column}`]]
            : [],
      };
    }
  }
};

const element = <K extends keyof HTMLElementTagNameMap>(
  tag: K,
  content?: string,
) => {
  const node = document.createElement(tag);
  if (content !== undefined) node.textContent = content;
  return node;
};

const renderTable = ({ title, columns, rows }: Table) => {
  const wrap = element("div");
  wrap.className = "result-table";
  wrap.tabIndex = 0;
  wrap.setAttribute("role", "region");
  wrap.setAttribute("aria-label", title);
  const table = element("table");
  table.createCaption().textContent = title;
  const header = table.createTHead().insertRow();
  for (const column of columns) {
    const cell = element("th", column);
    cell.scope = "col";
    header.append(cell);
  }
  const body = table.createTBody();
  const shown = rows.slice(0, 50);
  for (const cells of shown) {
    const row = body.insertRow();
    for (const cell of cells) row.insertCell().textContent = cell;
  }
  wrap.append(table);
  if (shown.length < rows.length)
    wrap.append(
      element(
        "p",
        `Showing ${shown.length} of ${rows.length} rows. Open Raw JSON for the full result.`,
      ),
    );
  return wrap;
};

export const renderResult = (
  container: HTMLElement,
  result: PlaygroundResult,
) => {
  const report = describe(result);
  container.replaceChildren();
  if (report.summary) container.append(element("p", report.summary));
  const facts = report.facts?.filter(([, value]) => value);
  const graph =
    result.kind === "alloy-outline"
      ? renderOutlineGraph(
          buildOutlineGraph(result.output.outline, result.output.lint),
        )
      : undefined;
  if (facts?.length) {
    const list = element("dl");
    list.className = "result-facts";
    for (const [label, value] of facts) {
      const pair = element("div");
      pair.append(element("dt", label), element("dd", value));
      list.append(pair);
    }
    container.append(list);
  }
  if (graph) container.append(graph);
  for (const table of report.tables ?? [])
    if (table.rows.length) container.append(renderTable(table));
  if (report.note) container.append(element("p", report.note));
  return report.label;
};
