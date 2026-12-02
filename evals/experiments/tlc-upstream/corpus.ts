import assert from "node:assert/strict";

export const upstreamRevision = "5a47802b5c391f59ecdd44117981f4ff8c0656ba";
export const upstreamDirectory = "tlatools/org.lamport.tlatools/test-model";
export const jarSha256 =
  "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88";
export const limits = {
  timeoutMs: 25_000,
  maxBuffer: 4 * 1024 * 1024,
  tlc: { workers: 1, seed: 16, heapMiB: 512 },
  native: { maxStates: 100_000, maxDepth: 10_000, maxWork: 50_000_000 },
  irVersion: 2,
} as const;

export type ModelCase = {
  readonly config: string;
  readonly module: string | null;
};
export const statuses = [
  "matched",
  "known-difference",
  "violation-order",
  "difference",
  "empty",
  "bounded",
  "unsupported",
  "candidate-error",
  "reference-rejected",
  "reference-error",
  "execution-error",
  "backend-difference",
  "unmapped",
  "timeout",
] as const;
export interface Row {
  readonly config: string;
  readonly status: (typeof statuses)[number];
  readonly differences: readonly string[];
}
export interface Shard {
  readonly manifest: string;
  readonly shard: number;
  readonly rows: readonly Row[];
}

const alternateModules = new Map([
  // See the corresponding TLC junit tests for the -config argument and root.
  ...["1", "1Bx", "1By", "2", "2Cx", "2Cy"].map(
    (suffix) =>
      [
        `BidirectionalTransitions${suffix}.cfg`,
        "BidirectionalTransitions.tla",
      ] as const,
  ),
  ...[1, 2, 3, 4].map(
    (suffix) =>
      [
        `EvalOrder/InitEvalOrder${suffix}.cfg`,
        "EvalOrder/InitEvalOrder.tla",
      ] as const,
  ),
  ["Loop/SystemLoopWeakFair.cfg", "Loop/SystemLoop.tla"],
  [
    "simulation/BenchmarkSpec/MCInv.cfg",
    "simulation/BenchmarkSpec/BenchmarkSpec.tla",
  ],
]);

export function inventory(files: readonly string[]) {
  const modules = new Set(files.filter((file) => file.endsWith(".tla")));
  const cases = files
    .filter((file) => file.endsWith(".cfg"))
    .sort()
    .map((config): ModelCase => {
      const sameStem = config.replace(/\.cfg$/, ".tla");
      const alternate =
        alternateModules.get(config) ??
        (config.startsWith("simulation/BasicMultiTrace/")
          ? "simulation/BasicMultiTrace/BasicMultiTrace.tla"
          : undefined);
      return {
        config,
        module: modules.has(sameStem)
          ? sameStem
          : alternate && modules.has(alternate)
            ? alternate
            : null,
      };
    });
  const configured = new Set(cases.map(({ module }) => module));
  return {
    cases,
    unconfigured: [...modules].filter((file) => !configured.has(file)).sort(),
  };
}

export function moduleReferences(source: string): readonly string[] {
  let depth = 0;
  const visible = source.replace(
    /\(\*|\*\)|\\\*[^\n]*|"(?:\\.|[^"\\\n])*"|[^("*/\\]+|./g,
    (token) => {
      if (token === "(*") depth++;
      if (token === "*)") depth = Math.max(0, depth - 1);
      return depth ||
        token === "*)" ||
        token.startsWith('"') ||
        token.startsWith("\\*")
        ? " "
        : token;
    },
  );
  return [
    ...visible.matchAll(
      /\bEXTENDS\s+([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)*)|\bINSTANCE\s+([A-Za-z_]\w*)/g,
    ),
  ].flatMap(([, extensions, instance]) =>
    extensions
      ? extensions.split(",").map((value) => value.trim())
      : instance
        ? [instance]
        : [],
  );
}

export const shardCases = <T>(
  cases: readonly T[],
  shard: number,
  shards: number,
) => cases.filter((_, index) => index % shards === shard);

export function mergeRows(
  ids: readonly string[],
  shards: number,
  manifest: string,
  reports: readonly Shard[],
) {
  assert.equal(reports.length, shards, "Missing or duplicate shard reports");
  const rows = new Map<string, Row>();
  const seen = new Set<number>();
  for (const report of reports) {
    assert.equal(
      report.manifest,
      manifest,
      "Report refers to a different manifest",
    );
    assert.ok(
      Number.isInteger(report.shard) &&
        report.shard >= 0 &&
        report.shard < shards,
    );
    assert.ok(!seen.has(report.shard), "Duplicate shard number");
    seen.add(report.shard);
    assert.deepEqual(
      report.rows.map(({ config }) => config),
      shardCases(ids, report.shard, shards),
      `Wrong case coverage on shard ${report.shard}`,
    );
    for (const row of report.rows) {
      assert.ok(
        statuses.includes(row.status) && Array.isArray(row.differences),
      );
      rows.set(row.config, row);
    }
  }
  return ids.map((id) => {
    const row = rows.get(id);
    assert.ok(row, `Missing case ${id}`);
    return row;
  });
}
