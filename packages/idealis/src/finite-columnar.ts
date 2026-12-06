import type {
  ColumnarFiniteModel,
  CompactFiniteModel,
  FiniteModel,
  FiniteModelArtifact,
} from "./contracts.js";
import { compactFiniteModel, parseFiniteModel } from "./finite.js";
import { PortableCoreError } from "./portable-value.js";
import { isRecord } from "./trace.js";

const FIELDS = [
  "format",
  "version",
  "name",
  "values",
  "labels",
  "initial",
  "keys",
  "violations",
  "degrees",
  "actions",
  "targets",
  "observations",
] as const;

const fail = (message: string): never => {
  throw new PortableCoreError(
    "protocol",
    `Invalid columnar finite model: ${message}`,
  );
};

const integers = (value: unknown, what: string, min: number): number[] => {
  if (!Array.isArray(value)) return fail(what);
  for (const n of value) if (!Number.isSafeInteger(n) || n < min) fail(what);
  return value as number[];
};

/** Lay a finite model out column by column; values and labels are interned as in compact. */
export const encodeColumnarFiniteModel = (
  artifact: FiniteModelArtifact,
): ColumnarFiniteModel => {
  const compact = compactFiniteModel(artifact);
  const degrees: number[] = [];
  const actions: number[] = [];
  const targets: number[] = [];
  const observations: number[] = [];
  compact.states.forEach(([, , transitions], source) => {
    degrees.push(transitions.length);
    for (const [action, target, observation] of transitions) {
      actions.push(action);
      targets.push(target - source);
      observations.push(observation);
    }
  });
  return {
    format: "modelt.finite-model-columnar",
    version: 1,
    name: compact.name,
    values: compact.values,
    labels: compact.labels,
    initial: compact.initial,
    keys: compact.states.map(([key]) => key),
    violations: compact.states.map(([, violations]) => violations),
    degrees,
    actions,
    targets,
    observations,
  };
};

/**
 * Check the columns line up, then load through the compact parser, which owns the
 * remaining checks (index ranges, duplicate keys, value shapes).
 */
export const parseColumnarFiniteModel = (value: unknown): FiniteModel => {
  if (!isRecord(value)) return fail("not an object");
  const keysOf = Object.keys(value);
  if (keysOf.length !== FIELDS.length || !FIELDS.every((f) => f in value))
    fail("fields");
  if (value.format !== "modelt.finite-model-columnar" || value.version !== 1)
    throw new PortableCoreError(
      "protocol",
      "Unsupported columnar finite model",
    );
  const { keys, violations } = value;
  if (
    !Array.isArray(keys) ||
    !Array.isArray(violations) ||
    violations.length !== keys.length
  )
    fail("keys and violations");
  const degrees = integers(value.degrees, "degrees", 0);
  const actions = integers(value.actions, "actions", 0);
  const targets = integers(value.targets, "targets", Number.MIN_SAFE_INTEGER);
  const observations = integers(value.observations, "observations", 0);
  if (degrees.length !== (keys as unknown[]).length) fail("degrees");
  const edges = degrees.reduce((n, d) => n + d, 0);
  if (
    actions.length !== edges ||
    targets.length !== edges ||
    observations.length !== edges
  )
    fail("edge columns");
  let edge = 0;
  const states = (keys as unknown[]).map((key, source) => {
    const transitions: [number, number, number][] = [];
    for (let i = 0; i < degrees[source]!; i++, edge++)
      transitions.push([
        actions[edge]!,
        source + targets[edge]!,
        observations[edge]!,
      ]);
    return [key, (violations as unknown[])[source], transitions];
  });
  const compact = {
    format: "modelt.finite-model",
    version: 2,
    name: value.name,
    values: value.values,
    labels: value.labels,
    initial: value.initial,
    states,
  } as unknown as CompactFiniteModel;
  return parseFiniteModel(compact);
};
