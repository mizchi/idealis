import type { ExplorationBounds } from "./checker.js";
import { checkConformance } from "./conformance.js";
import type {
  CompactFiniteModel,
  FiniteModel,
  FiniteModelArtifact,
  FiniteModelEncoding,
  FiniteProvenance,
  FiniteProvenanceCheck,
  FiniteProvenanceDrift,
  Model,
  PortableEncoding,
  PortableResult,
  PortableTrace,
  PortableValue,
} from "./contracts.js";
import {
  normalizePortableValue,
  PortableCoreError,
  parsePortableTrace,
  toPortableValue,
} from "./portable-value.js";
import { isRecord } from "./trace.js";
import { IDEALIS_VERSION } from "./version.js";

export {
  encodeColumnarFiniteModel,
  parseColumnarFiniteModel,
} from "./finite-columnar.js";
export type {
  ColumnarFiniteModel,
  CompactFiniteModel,
  FiniteModel,
  FiniteModelArtifact,
  FiniteModelEncoding,
  FiniteProvenance,
  FiniteProvenanceCheck,
  FiniteProvenanceDrift,
} from "./contracts.js";

export interface FiniteCompilation {
  readonly status: "complete" | "bounded" | "empty";
  readonly model?: FiniteModel;
  readonly states: number;
  readonly edges: number;
}

export const compileFiniteModel = <State, Action, Observation>(
  model: Model<State, Action, Observation>,
  bounds: ExplorationBounds,
  encoding: PortableEncoding<State, Action, Observation> = {},
): FiniteCompilation => {
  if (
    !Number.isSafeInteger(bounds.maxDepth) ||
    bounds.maxDepth < 0 ||
    !Number.isSafeInteger(bounds.maxStates) ||
    bounds.maxStates < 1
  )
    throw new RangeError("Invalid finite model bounds");
  const queue: { state: State; depth: number; key: string }[] = [];
  const visited = new Set<string>();
  let bounded = false;
  let edges = 0;
  const accept = (state: State, depth: number): string => {
    const key = model.key(state);
    if (visited.has(key)) return key;
    if (depth > bounds.maxDepth || visited.size === bounds.maxStates) {
      bounded = true;
      return key;
    }
    visited.add(key);
    queue.push({ state, depth, key });
    return key;
  };
  const initial = model.initial().map((entry) => ({
    key: accept(entry.state, 0),
    observation: normalizePortableValue(
      (encoding.observation ?? toPortableValue)(entry.observation),
    ),
  }));
  const states: FiniteModel["states"][number][] = [];
  for (let index = 0; index < queue.length; index++) {
    const entry = queue[index];
    if (!entry) continue;
    const actions = new Map(
      model
        .actions(entry.state)
        .map((action) => [
          JSON.stringify(
            normalizePortableValue(
              (encoding.action ?? toPortableValue)(action),
            ),
          ),
          action,
        ]),
    );
    const transitions = [...actions.values()].flatMap((action) =>
      model.step(entry.state, action).map((successor) => {
        edges++;
        return {
          action: normalizePortableValue(
            (encoding.action ?? toPortableValue)(action),
          ),
          target: accept(successor.state, entry.depth + 1),
          observation: normalizePortableValue(
            (encoding.observation ?? toPortableValue)(successor.observation),
          ),
        };
      }),
    );
    states.push({
      key: entry.key,
      violations: (model.invariants ?? [])
        .filter((property) => !property.check(entry.state))
        .map((property) => property.name),
      transitions,
    });
  }
  if (bounded) return { status: "bounded", states: visited.size, edges };
  if (initial.length === 0) return { status: "empty", states: 0, edges: 0 };
  return {
    status: "complete",
    states: states.length,
    edges,
    model: parseFiniteModel({
      format: "modelt.finite-model",
      version: 1,
      name: model.name,
      initial,
      states,
    }),
  };
};

const object = (
  value: unknown,
  fields: readonly string[],
): Record<string, unknown> => {
  if (
    !isRecord(value) ||
    Object.keys(value).length !== fields.length ||
    fields.some((field) => !Object.hasOwn(value, field))
  )
    throw new PortableCoreError("protocol", "Invalid finite model fields");
  return value;
};
const text = (value: unknown): string => {
  if (typeof value !== "string")
    throw new PortableCoreError("protocol", "Invalid finite model string");
  normalizePortableValue({ type: "string", value });
  return value;
};
const checkedKeys = (states: FiniteModel["states"]): Set<string> => {
  const keys = new Set(states.map((state) => state.key));
  if (
    keys.size !== states.length ||
    states.some((state) =>
      state.transitions.some((edge) => !keys.has(edge.target)),
    )
  )
    throw new PortableCoreError(
      "protocol",
      "Duplicate state or missing target",
    );
  return keys;
};
const tuple = (value: unknown, length: number): readonly unknown[] => {
  if (!Array.isArray(value) || value.length !== length)
    throw new PortableCoreError("protocol", "Invalid compact finite tuple");
  return value;
};
const list = (value: unknown): readonly unknown[] => {
  if (!Array.isArray(value))
    throw new PortableCoreError("protocol", "Invalid compact finite list");
  return value;
};
const lookup = <T>(table: readonly T[], index: unknown): T => {
  if (
    typeof index !== "number" ||
    !Number.isSafeInteger(index) ||
    index < 0 ||
    index >= table.length
  )
    throw new PortableCoreError("protocol", "Invalid compact finite index");
  return table[index] as T;
};
const parseCompact = (value: unknown): FiniteModel => {
  const source = object(value, [
    "format",
    "version",
    "name",
    "values",
    "labels",
    "initial",
    "states",
  ]);
  if (source.format !== "modelt.finite-model" || source.version !== 2)
    throw new PortableCoreError("protocol", "Unsupported finite model");
  const values = list(source.values).map((entry) =>
    normalizePortableValue(entry),
  );
  const labels = list(source.labels).map((entry) => text(entry));
  const rows = list(source.states).map((entry) => tuple(entry, 3));
  const keys = rows.map(([key]) => text(key));
  const states = rows.map(([, violations, transitions], index) => ({
    key: keys[index] as string,
    violations: list(violations).map((label) => lookup(labels, label)),
    transitions: list(transitions).map((edge) => {
      const [action, target, observation] = tuple(edge, 3);
      return {
        action: lookup(values, action),
        target: lookup(keys, target),
        observation: lookup(values, observation),
      };
    }),
  }));
  checkedKeys(states);
  const initial = list(source.initial).map((entry) => {
    const [state, observation] = tuple(entry, 2);
    return {
      key: lookup(keys, state),
      observation: lookup(values, observation),
    };
  });
  return {
    format: "modelt.finite-model",
    version: 1,
    name: text(source.name),
    initial,
    states,
  };
};
const parseExpanded = (value: unknown): FiniteModel => {
  const source = object(value, [
    "format",
    "version",
    "name",
    "initial",
    "states",
  ]);
  if (
    source.format !== "modelt.finite-model" ||
    source.version !== 1 ||
    !Array.isArray(source.initial) ||
    !Array.isArray(source.states)
  )
    throw new PortableCoreError("protocol", "Unsupported finite model");
  const states = source.states.map((state: unknown) => {
    const entry = object(state, ["key", "violations", "transitions"]);
    if (!Array.isArray(entry.violations) || !Array.isArray(entry.transitions))
      throw new PortableCoreError("protocol", "Invalid finite state");
    return {
      key: text(entry.key),
      violations: entry.violations.map((name: unknown) => text(name)),
      transitions: entry.transitions.map((transition: unknown) => {
        const edge = object(transition, ["action", "target", "observation"]);
        return {
          action: normalizePortableValue(edge.action),
          target: text(edge.target),
          observation: normalizePortableValue(edge.observation),
        };
      }),
    };
  });
  const keys = checkedKeys(states);
  const initial = source.initial.map((value: unknown) => {
    const entry = object(value, ["key", "observation"]);
    const key = text(entry.key);
    if (!keys.has(key))
      throw new PortableCoreError("protocol", "Missing initial state");
    return { key, observation: normalizePortableValue(entry.observation) };
  });
  return {
    format: "modelt.finite-model",
    version: 1,
    name: text(source.name),
    initial,
    states,
  };
};

/**
 * Validate either serialized form (expanded v1 or compact v2) and return the
 * expanded in-memory model. Both forms denote the same graph.
 */
export const parseFiniteModel = (value: unknown): FiniteModel =>
  isRecord(value) && value.version === 2
    ? parseCompact(value)
    : parseExpanded(value);

/** Intern actions, observations and labels; edges refer to them by index. */
export const compactFiniteModel = (
  artifact: FiniteModelArtifact,
): CompactFiniteModel => {
  const model = parseFiniteModel(artifact);
  const values: FiniteModel["initial"][number]["observation"][] = [];
  const valueIndex = new Map<string, number>();
  const value = (entry: (typeof values)[number]): number => {
    const key = JSON.stringify(entry);
    let index = valueIndex.get(key);
    if (index === undefined) {
      index = values.length;
      values.push(entry);
      valueIndex.set(key, index);
    }
    return index;
  };
  const labels: string[] = [];
  const labelIndex = new Map<string, number>();
  const label = (name: string): number => {
    let index = labelIndex.get(name);
    if (index === undefined) {
      index = labels.length;
      labels.push(name);
      labelIndex.set(name, index);
    }
    return index;
  };
  const stateIndex = new Map(model.states.map((state, i) => [state.key, i]));
  const target = (key: string) => stateIndex.get(key) as number;
  const initial = model.initial.map(
    (entry) => [target(entry.key), value(entry.observation)] as const,
  );
  const states = model.states.map(
    (state) =>
      [
        state.key,
        state.violations.map(label),
        state.transitions.map(
          (edge) =>
            [
              value(edge.action),
              target(edge.target),
              value(edge.observation),
            ] as const,
        ),
      ] as const,
  );
  return {
    format: "modelt.finite-model",
    version: 2,
    name: model.name,
    values,
    labels,
    initial,
    states,
  };
};

/**
 * Serialize a finite model. `expanded` (default) is minified v1 JSON.
 * `compact` is v2 JSON with one interned value and one state per line so
 * that diffs of tracked artifacts stay local.
 */
export const stringifyFiniteModel = (
  artifact: FiniteModelArtifact,
  options: { readonly encoding?: FiniteModelEncoding } = {},
): string => {
  if ((options.encoding ?? "expanded") === "expanded")
    return JSON.stringify(parseFiniteModel(artifact));
  const model = compactFiniteModel(artifact);
  const line = (entry: unknown) => JSON.stringify(entry);
  return [
    `{"format":${line(model.format)},"version":2,"name":${line(model.name)},`,
    `"labels":${line(model.labels)},`,
    `"values":[`,
    model.values.map(line).join(",\n"),
    `],`,
    `"initial":${line(model.initial)},`,
    `"states":[`,
    model.states.map(line).join(",\n"),
    `]}`,
  ]
    .filter((part) => part !== "")
    .join("\n");
};

export const createFiniteModel = (
  artifact: FiniteModelArtifact,
): Model<string, PortableValue, PortableValue> => {
  const model = parseFiniteModel(artifact);
  const states = new Map(model.states.map((state) => [state.key, state]));
  const indexed = new Map<
    string,
    Map<string, FiniteModel["states"][number]["transitions"][number][]>
  >();
  for (const state of model.states) {
    const actions = new Map<
      string,
      FiniteModel["states"][number]["transitions"][number][]
    >();
    for (const edge of state.transitions) {
      const key = JSON.stringify(edge.action);
      const edges = actions.get(key) ?? [];
      edges.push(edge);
      actions.set(key, edges);
    }
    indexed.set(state.key, actions);
  }
  const violations = [
    ...new Set(model.states.flatMap((state) => state.violations)),
  ];
  return {
    name: model.name,
    initial: () =>
      model.initial.map((entry) => ({
        state: entry.key,
        observation: entry.observation,
      })),
    key: (state) => state,
    actions: (state) =>
      [...(indexed.get(state)?.values() ?? [])].flatMap((edges) =>
        edges[0] ? [edges[0].action] : [],
      ),
    step: (state, action) =>
      (
        indexed
          .get(state)
          ?.get(JSON.stringify(normalizePortableValue(action))) ?? []
      ).map((edge) => ({ state: edge.target, observation: edge.observation })),
    invariants: violations.map((name) => ({
      name,
      check: (state) => !(states.get(state)?.violations.includes(name) ?? true),
    })),
  };
};

export const checkFiniteHistory = async (
  model: Model<string, PortableValue, PortableValue>,
  trace: PortableTrace,
): Promise<PortableResult> => {
  const history = parsePortableTrace(trace);
  if (history.model !== model.name)
    throw new PortableCoreError(
      "protocol",
      "Finite history model or format differs",
    );
  let index = 0;
  const result = await checkConformance(
    model,
    {
      reset: () => history.initial,
      step: () => {
        const step = history.steps[index++];
        if (!step)
          throw new PortableCoreError("protocol", "Missing history step");
        return step.observation;
      },
    },
    history.steps.map((step) => step.action),
  );
  return {
    ...result,
    trace: { ...result.trace, format: "modelt.portable-trace" },
  };
};

const PRODUCER = Object.freeze({
  name: "@mizchi/idealis",
  version: IDEALIS_VERSION,
});
const SHA256 = /^[0-9a-f]{64}$/;

const sha256 = async (text: string): Promise<string> =>
  Array.from(
    new Uint8Array(
      await globalThis.crypto.subtle.digest(
        "SHA-256",
        new TextEncoder().encode(text),
      ),
    ),
    (byte) => byte.toString(16).padStart(2, "0"),
  ).join("");

const digestSources = async (
  sources: Readonly<Record<string, string>>,
): Promise<Record<string, string>> => {
  const out: Record<string, string> = {};
  for (const name of Object.keys(sources).sort())
    out[name] = await sha256(sources[name]!);
  return out;
};

/**
 * Record where a compiled artifact came from: this idealis version, the artifact's
 * digest, whether exploration completed, and a digest of each source text.
 * Only a complete compilation yields an artifact; bounded and empty ones are refused.
 */
export const createFiniteProvenance = async (
  compilation: FiniteCompilation,
  options: {
    readonly bounds: ExplorationBounds;
    readonly sources: Readonly<Record<string, string>>;
    readonly producer?: { readonly name: string; readonly version: string };
  },
): Promise<FiniteProvenance> => {
  if (compilation.status !== "complete" || !compilation.model)
    throw new PortableCoreError(
      "protocol",
      `A ${compilation.status} compilation has no artifact to record`,
    );
  return parseFiniteProvenance({
    format: "modelt.finite-provenance",
    version: 1,
    producer: { ...(options.producer ?? PRODUCER) },
    artifact: {
      name: compilation.model.name,
      sha256: await sha256(stringifyFiniteModel(compilation.model)),
    },
    compilation: {
      states: compilation.states,
      edges: compilation.edges,
      bounds: {
        maxDepth: options.bounds.maxDepth,
        maxStates: options.bounds.maxStates,
      },
    },
    sources: await digestSources(options.sources),
  });
};

const provenanceText = (value: unknown, what: string): string => {
  if (typeof value !== "string" || value === "")
    throw new PortableCoreError(
      "protocol",
      `Invalid finite provenance: ${what}`,
    );
  return value;
};

const provenanceCount = (value: unknown, what: string): number => {
  if (!Number.isSafeInteger(value) || (value as number) < 0)
    throw new PortableCoreError(
      "protocol",
      `Invalid finite provenance: ${what}`,
    );
  return value as number;
};

const provenanceDigest = (value: unknown, what: string): string => {
  if (typeof value !== "string" || !SHA256.test(value))
    throw new PortableCoreError(
      "protocol",
      `Invalid finite provenance: ${what}`,
    );
  return value;
};

export const parseFiniteProvenance = (value: unknown): FiniteProvenance => {
  if (
    !isRecord(value) ||
    value.format !== "modelt.finite-provenance" ||
    value.version !== 1
  )
    throw new PortableCoreError(
      "protocol",
      "Unsupported finite provenance format or version",
    );
  const { producer, artifact, compilation, sources } = value;
  if (
    !isRecord(producer) ||
    !isRecord(artifact) ||
    !isRecord(compilation) ||
    !isRecord(sources)
  )
    throw new PortableCoreError(
      "protocol",
      "Invalid finite provenance: missing section",
    );
  const bounds = compilation.bounds;
  if (!isRecord(bounds))
    throw new PortableCoreError(
      "protocol",
      "Invalid finite provenance: bounds",
    );
  const digests: Record<string, string> = {};
  for (const name of Object.keys(sources).sort())
    digests[provenanceText(name, "source name")] = provenanceDigest(
      sources[name],
      `source ${name}`,
    );
  return {
    format: "modelt.finite-provenance",
    version: 1,
    producer: {
      name: provenanceText(producer.name, "producer name"),
      version: provenanceText(producer.version, "producer version"),
    },
    artifact: {
      name: provenanceText(artifact.name, "artifact name"),
      sha256: provenanceDigest(artifact.sha256, "artifact digest"),
    },
    compilation: {
      states: provenanceCount(compilation.states, "states"),
      edges: provenanceCount(compilation.edges, "edges"),
      bounds: {
        maxDepth: provenanceCount(bounds.maxDepth, "maxDepth"),
        maxStates: provenanceCount(bounds.maxStates, "maxStates"),
      },
    },
    sources: digests,
  };
};

/**
 * Decide whether a recorded artifact is still what compiling would produce now.
 * Sources are compared by digest; the artifact, when given, against its recorded
 * digest. Every drift is listed, so one cause does not hide another.
 */
export const checkFiniteProvenance = async (
  recorded: FiniteProvenance,
  current: {
    readonly sources: Readonly<Record<string, string>>;
    readonly artifact?: FiniteModelArtifact;
    readonly producer?: { readonly name: string; readonly version: string };
  },
): Promise<FiniteProvenanceCheck> => {
  const provenance = parseFiniteProvenance(recorded);
  const reasons: FiniteProvenanceDrift[] = [];
  const producer = current.producer ?? PRODUCER;
  if (
    provenance.producer.name !== producer.name ||
    provenance.producer.version !== producer.version
  )
    reasons.push({
      kind: "producer",
      recorded: provenance.producer.version,
      current: producer.version,
    });
  const now = await digestSources(current.sources);
  for (const name of Object.keys(provenance.sources))
    if (!(name in now)) reasons.push({ kind: "source-removed", name });
    else if (now[name] !== provenance.sources[name])
      reasons.push({ kind: "source-changed", name });
  for (const name of Object.keys(now))
    if (!(name in provenance.sources))
      reasons.push({ kind: "source-added", name });
  if (
    current.artifact !== undefined &&
    (await sha256(stringifyFiniteModel(current.artifact))) !==
      provenance.artifact.sha256
  )
    reasons.push({ kind: "artifact" });
  return reasons.length ? { status: "stale", reasons } : { status: "fresh" };
};
