import assert from "node:assert/strict";
import type { Baseline, ChainCase } from "../nesting-chains/cases.js";
import type { Expectation, Outcome } from "../nesting-chains/outcome.js";
import { layerCells, sharingCells, sharingWork } from "./sources.js";

export interface Probe {
  readonly hits256: number;
  readonly hits128: number;
  readonly budgetExhausted: boolean;
}

export type Reuse = "work-only" | "depth-refusal" | "budget";

export const classify = (probe: Probe): Reuse =>
  probe.hits256 + probe.hits128 > 0
    ? "depth-refusal"
    : probe.budgetExhausted
      ? "budget"
      : "work-only";

export interface NamedInput {
  readonly name: string;
  readonly source: string;
  readonly config: string;
  readonly irVersion: 2;
}

export const inputs0121 = (): readonly NamedInput[] => [
  ...layerCells.map((cell) => ({
    name: `layers ${cell.label}`,
    ...cell.input,
    irVersion: 2 as const,
  })),
  ...sharingCells.map(([depth]) => ({
    name: `sharing-work-${depth}`,
    ...sharingWork(depth),
    irVersion: 2 as const,
  })),
];

const recorded = (baseline: Baseline, name: string): Expectation => {
  const found = baseline[name];
  assert.ok(found, `baseline for ${name}`);
  return found;
};

const chainFrom = /^recursive-(?:if-54|plain)-from-(\d+)$/;

export const derivedChainWork = (name: string): number | undefined => {
  const match = chainFrom.exec(name);
  return match === null ? undefined : 6 * (3 * Number(match[1]) + 2) + 26;
};

export interface Corrected {
  readonly cases: readonly ChainCase[];
  readonly reproductionOnly: readonly string[];
}

const withExpectation = (entry: ChainCase, rust: Outcome): ChainCase => ({
  ...entry,
  expect: {
    ts: entry.expect.ts,
    rust: { v1: entry.expect.rust.v1, v2: rust },
  },
});

export const correctedCases = (
  cases: readonly ChainCase[],
  before: Baseline,
  oracleAfter: Baseline,
  probes: Readonly<Record<string, Probe>>,
  preDerived: Readonly<Record<string, Outcome>> = {},
): Corrected => {
  const corrected: ChainCase[] = [];
  const reproductionOnly: string[] = [];
  for (const entry of cases) {
    const probe = probes[entry.name];
    if (probe === undefined) continue;
    const kind = classify(probe);
    if (kind === "depth-refusal") {
      corrected.push(
        withExpectation(
          entry,
          recorded(oracleAfter, entry.name).rust.v2 as Outcome,
        ),
      );
    } else if (kind === "budget") {
      const derived = preDerived[entry.name];
      if (derived === undefined) reproductionOnly.push(entry.name);
      else corrected.push(withExpectation(entry, derived));
    } else {
      const base = recorded(before, entry.name).rust.v2 as Outcome;
      assert.equal(base.stage, "result", `before result for ${entry.name}`);
      assert.ok(
        base.stage === "result" && base.work !== null && "work" in base,
        `before work for ${entry.name}`,
      );
      const work = derivedChainWork(entry.name);
      assert.ok(work !== undefined, `derived work for ${entry.name}`);
      assert.ok(
        work <= (base.work as number),
        `work of ${entry.name} within before`,
      );
      corrected.push(withExpectation(entry, { ...base, work }));
    }
  }
  return { cases: corrected, reproductionOnly };
};
