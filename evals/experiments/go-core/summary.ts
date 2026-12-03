// Summary of a go-core run, recomputed by replay from the saved raw samples.

export interface ColdRow {
  build: "normal" | "race";
  cache: "none" | "dir-empty" | "dir-warm";
  sample: number;
  phases: Record<string, number>;
}

export interface SecondRow {
  memoryCache: boolean;
  index: number;
  phases: Record<string, number>;
}

export interface WarmSample {
  workload: string;
  strategy: string;
  sample: number;
  ns: number;
  driverNs: number;
  paths: number;
  calls?: number;
  order: number;
  perPathUs: number;
}

export interface WorkloadSummary {
  name: string;
  paths: number;
  actions: number;
  exchanges: number;
  statuses: Record<string, number>;
  digests: Record<string, string>;
}

export interface WarmOutput {
  mode: "warm";
  race: boolean;
  workloads: WorkloadSummary[];
  samples: WarmSample[];
  fixed: { core: string; sample: number; ns: number; calls: number }[];
}

export interface Raw {
  cold: ColdRow[];
  second: { build: "normal" | "race"; rows: SecondRow[] }[];
  warm: WarmOutput;
  warmRace: WarmOutput;
}

export function median(values: number[]): number {
  if (values.length === 0) throw new Error("median of no samples");
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? (sorted[middle] as number)
    : ((sorted[middle - 1] as number) + (sorted[middle] as number)) / 2;
}

const round = (value: number, digits = 3) => Number(value.toFixed(digits));

function warmTable(output: WarmOutput) {
  const table: Record<
    string,
    Record<
      string,
      {
        totalMs: number;
        driverMs: number;
        corePerPathUs: number;
        coreShare: number;
      }
    >
  > = {};
  for (const workload of output.workloads) {
    const rows: (typeof table)[string] = {};
    const strategies = [
      ...new Set(
        output.samples
          .filter((row) => row.workload === workload.name)
          .map((row) => row.strategy),
      ),
    ];
    for (const strategy of strategies) {
      const samples = output.samples.filter(
        (row) => row.workload === workload.name && row.strategy === strategy,
      );
      rows[strategy] = {
        totalMs: round(median(samples.map((row) => row.ns / 1e6))),
        driverMs: round(median(samples.map((row) => row.driverNs / 1e6))),
        corePerPathUs: round(median(samples.map((row) => row.perPathUs))),
        coreShare: round(
          median(samples.map((row) => (row.ns - row.driverNs) / row.ns)),
        ),
      };
    }
    table[workload.name] = rows;
  }
  return table;
}

export function summarize(raw: Raw) {
  const cold: Record<string, Record<string, number>> = {};
  for (const build of ["normal", "race"] as const) {
    for (const cache of ["none", "dir-empty", "dir-warm"] as const) {
      const rows = raw.cold.filter(
        (row) => row.build === build && row.cache === cache,
      );
      if (rows.length === 0) continue;
      const entry: Record<string, number> = { samples: rows.length };
      for (const phase of [
        "runtimeMs",
        "compileMs",
        "instantiateMs",
        "totalMs",
      ]) {
        entry[phase] = round(
          median(rows.map((row) => row.phases[phase] ?? NaN)),
        );
      }
      cold[`${build}/${cache}`] = entry;
    }
  }
  const second: Record<string, number> = {};
  for (const { build, rows } of raw.second) {
    for (const memoryCache of [false, true]) {
      // index 0 fills the in-memory cache; later indexes are the "another core" cost.
      const later = rows.filter(
        (row) => row.memoryCache === memoryCache && row.index > 0,
      );
      second[`${build}/${memoryCache ? "memory-cache" : "no-cache"}`] = round(
        median(later.map((row) => row.phases.totalMs ?? NaN)),
      );
    }
  }
  const warm = warmTable(raw.warm);
  const warmRace = warmTable(raw.warmRace);
  const fixed: Record<string, number> = {};
  for (const core of ["wasm", "native"]) {
    const rows = raw.warm.fixed.filter((row) => row.core === core);
    if (rows.length > 0)
      fixed[`${core}UsPerCall`] = round(
        median(rows.map((row) => row.ns / row.calls / 1e3)),
      );
  }
  const ratios: Record<string, Record<string, number>> = {};
  for (const [workload, rows] of Object.entries(warm)) {
    const shared = rows.shared?.corePerPathUs;
    if (shared === undefined) continue;
    const entry: Record<string, number> = {};
    for (const [strategy, row] of Object.entries(rows)) {
      if (strategy === "shared" || strategy.startsWith("histories-")) continue;
      entry[`${strategy}/shared`] = round(row.corePerPathUs / shared);
    }
    const wasmKernel = rows["histories-wasm"]?.totalMs;
    const nativeKernel = rows["histories-native"]?.totalMs;
    if (wasmKernel !== undefined && nativeKernel !== undefined)
      entry["kernel native/wasm"] = round(nativeKernel / wasmKernel);
    ratios[workload] = entry;
  }
  const noneNormal = cold["normal/none"]?.totalMs;
  const warmNormal = cold["normal/dir-warm"]?.totalMs;
  const noneRace = cold["race/none"]?.totalMs;
  const warmRaceCold = cold["race/dir-warm"]?.totalMs;
  const cacheRatio = {
    normal:
      noneNormal && warmNormal ? round(warmNormal / noneNormal) : undefined,
    race: noneRace && warmRaceCold ? round(warmRaceCold / noneRace) : undefined,
  };
  const sharedPerPath = Object.values(warm)
    .map((rows) => rows.shared?.corePerPathUs)
    .filter((value): value is number => value !== undefined);
  const startupOverPath =
    noneNormal && sharedPerPath.length > 0
      ? round((noneNormal * 1e3) / Math.max(...sharedPerPath), 1)
      : undefined;
  const nativeRatios = Object.values(ratios)
    .map((entry) => entry["native-proto/shared"])
    .filter((value): value is number => value !== undefined);
  const decisions = {
    compileCache:
      (cacheRatio.normal ?? 1) <= 0.5 || (cacheRatio.race ?? 1) <= 0.5,
    processShare: (startupOverPath ?? 0) >= 10,
    nativeCore:
      nativeRatios.some((ratio) => ratio <= 0.67) &&
      nativeRatios.every((ratio) => ratio <= 1.1),
  };
  return {
    cold,
    second,
    warm,
    warmRace,
    fixed,
    ratios,
    criteria: { cacheRatio, startupOverPath, nativeRatios },
    decisions,
  };
}
