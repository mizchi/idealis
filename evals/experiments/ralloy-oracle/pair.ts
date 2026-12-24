import assert from "node:assert/strict";
import { appendFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";

// pair <plan> <baseline> <candidate> <candidate-confirmation> <baseline-confirmation> <output>
// Thresholds are fixed in each plan before measuring.
const [plan, ...rest] = process.argv.slice(2);
const output = rest.at(-1);
const paths = rest.slice(0, -1);
assert.ok(plan && output && paths.length === 4);
const thresholds: Record<string, (name: string) => number> = {
  // evals/plans/0079-ralloy-nary-relations.md
  "0079-ralloy-nary-relations": () => 1.1,
  // evals/plans/0080-ralloy-sig-hierarchy.md
  "0080-ralloy-sig-hierarchy": () => 1.1,
  // evals/plans/0080a-ralloy-hierarchy-indices.md (same thresholds as 0080)
  "0080a-ralloy-hierarchy-indices": () => 1.1,
  // evals/plans/0081-ralloy-parameterized-predicates.md
  "0081-ralloy-parameterized-predicates": () => 1.1,
  // evals/plans/0082-ralloy-integers.md
  "0082-ralloy-integers": () => 1.1,
  // evals/plans/0083-ralloy-symmetry.md
  "0083-ralloy-symmetry": (name) => (name === "core-set-algebra" ? 0.5 : 1.1),
  // evals/plans/0083a-ralloy-symmetry-setup.md (same thresholds as 0083)
  "0083a-ralloy-symmetry-setup": (name) =>
    name === "core-set-algebra" ? 0.5 : 1.1,
  // evals/plans/0083b-ralloy-cumulative.md: report only, no threshold.
  "0083b-ralloy-cumulative": () => Number.POSITIVE_INFINITY,
  // evals/plans/0084-ralloy-incremental-symmetry.md
  "0084-ralloy-incremental-symmetry": () => 1.1,
  // evals/plans/0084a-ralloy-symmetry-tables.md (same thresholds as 0084)
  "0084a-ralloy-symmetry-tables": () => 1.1,
  // evals/plans/0085-ralloy-sat-backend.md
  "0085-ralloy-sat-backend": () => 1.1,
  // evals/plans/0086-ralloy-sat-hierarchy-integers.md
  "0086-ralloy-sat-hierarchy-integers": () => 1.1,
  // evals/plans/0086a-ralloy-sat-remeasure.md (same thresholds as 0086)
  "0086a-ralloy-sat-remeasure": () => 1.1,
  // evals/plans/0088-ralloy-portfolio.md and 0088a (same thresholds)
  "0088-ralloy-portfolio": () => 1.1,
  "0088a-ralloy-portfolio-remeasure": () => 1.1,
  // evals/plans/0143-ralloy-portfolio-load-watch.md
  "0143-ralloy-portfolio-load-watch": () => 1.1,
  // evals/plans/0144-ralloy-sat-symmetry-breaking.md
  "0144-ralloy-sat-symmetry-breaking": () => 1.1,
  "0144a-ralloy-sat-staged-symmetry-breaking": () => 1.1,
  // evals/plans/0183-ralloy-fixed-orders.md
  "0183-ralloy-fixed-orders": () => 1.1,
  // evals/plans/0184-ralloy-variable-elimination.md
  "0184-ralloy-variable-elimination": () => 1.1,
  // evals/plans/0184a-ralloy-variable-elimination-first-stage.md
  "0184a-ralloy-variable-elimination-first-stage": () => 1.1,
  // evals/plans/0184b-ralloy-variable-elimination-fixed-values.md
  "0184b-ralloy-variable-elimination-fixed-values": () => 1.1,
};
// Plans that void a set when the 1-minute load went above this in any run.
const loadCeilings: Record<string, number> = {
  "0143-ralloy-portfolio-load-watch": 8,
  "0144-ralloy-sat-symmetry-breaking": 8,
  "0144a-ralloy-sat-staged-symmetry-breaking": 8,
  "0183-ralloy-fixed-orders": 3,
  "0184-ralloy-variable-elimination": 3,
  "0184a-ralloy-variable-elimination-first-stage": 3,
  "0184b-ralloy-variable-elimination-fixed-values": 3,
};
const required = thresholds[plan];
assert.ok(required, plan);
type Estimate = {
  name: string;
  medianNs: number;
  confidence: { lower_bound: number; upper_bound: number };
};
const runs = await Promise.all(
  paths.map(async (path) => ({
    manifest: JSON.parse(await readFile(join(path, "manifest.json"), "utf8")),
    result: JSON.parse(await readFile(join(path, "result.json"), "utf8")),
    load: loadCeilings[plan]
      ? (JSON.parse(await readFile(join(path, "load.json"), "utf8")) as {
          maxOneMinute: number;
        })
      : undefined,
  })),
);
const maxLoad = runs.map((run) => run.load?.maxOneMinute);
const ceiling = loadCeilings[plan];
const voided =
  ceiling !== undefined && maxLoad.some((value) => (value ?? 0) > ceiling);
const [before, after, afterConfirmation, beforeConfirmation] = runs;
assert.ok(before && after && afterConfirmation && beforeConfirmation);
const hash = (run: typeof before) => run.manifest.binary.sha256;
assert.equal(hash(before), hash(beforeConfirmation));
assert.equal(hash(after), hash(afterConfirmation));
assert.notEqual(hash(before), hash(after));
for (const run of runs) {
  assert.equal(run.result.status, "complete");
  assert.equal(run.manifest.benchSource, before.manifest.benchSource);
}
const estimate = (run: typeof before, name: string): Estimate => {
  const value = run.result.results.find(
    (entry: Estimate) => entry.name === name,
  );
  assert.ok(value, name);
  return value;
};
const rows = (before.result.results as Estimate[]).map(({ name }) => {
  const [b, a, ac, bc] = runs.map((run) => estimate(run, name));
  const developmentRatio = a!.medianNs / b!.medianNs;
  const confirmationRatio = ac!.medianNs / bc!.medianNs;
  const requiredRatio = required(name);
  return {
    name,
    baselineNs: b!.medianNs,
    candidateNs: a!.medianNs,
    developmentRatio,
    confirmationRatio,
    confidenceIntervals: [b, a, ac, bc].map((value) => value!.confidence),
    requiredRatio,
    accepted:
      developmentRatio <= requiredRatio && confirmationRatio <= requiredRatio,
  };
});
const result = {
  status: "complete",
  plan,
  // A voided set is kept as a record and decides nothing (plan 0143).
  decision: voided
    ? "void"
    : rows.every((row) => row.accepted)
      ? "adopt"
      : "hold",
  maxLoad,
  loadCeiling: ceiling,
  rejected: rows.filter((row) => !row.accepted).map((row) => row.name),
  runs: paths,
  rows,
};
await mkdir(dirname(output), { recursive: true });
await mkdir(output);
await writeFile(
  join(output, "result.json"),
  `${JSON.stringify(result, null, 2)}\n`,
  { flag: "wx" },
);
await appendFile(
  "evals/runs/ledger.jsonl",
  `${JSON.stringify({ runId: basename(output), kind: "ralloy-comparison", plan, status: "complete", decision: result.decision })}\n`,
);
console.log(
  JSON.stringify({ decision: result.decision, rejected: result.rejected }),
);
