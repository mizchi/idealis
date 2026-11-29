import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isRecord } from "../../../packages/idealis/src/trace.js";
import type { PathCell } from "./paths-0121.js";
import { closedWork, type Family } from "./sources.js";

type Cells = Record<string, Record<string, Record<string, PathCell>>>;
const load = (directory: string, side: string): Cells => {
  const parsed: unknown = JSON.parse(
    readFileSync(join(directory, `${side}.json`), "utf8"),
  );
  assert.ok(isRecord(parsed) && isRecord(parsed.cases));
  return parsed.cases as Cells;
};

const canonical = (value: unknown): string => {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (isRecord(value))
    return `{${Object.keys(value)
      .sort()
      .map((key) => `${JSON.stringify(key)}:${canonical(value[key])}`)
      .join(",")}}`;
  return JSON.stringify(value) ?? "null";
};

const [directory, output] = process.argv.slice(2);
assert.ok(directory && output, "usage: directory output");
const before = load(directory, "before");
const after = load(directory, "after");
const oracle = load(directory, "oracle");
const oracleAfter = load(directory, "oracle-after");
const paths = ["ts-wasm", "ts-native", "rust-wasm", "rust-native"];

const report = {
  cells: 0,
  compileFailureCells: 0,
  compileTextDifferences: [] as string[],
  irDifferences: [] as string[],
  programWireDifferences: [] as string[],
  v1: { compared: 0, differences: [] as string[] },
  oracleFaithful: { compared: 0, differences: [] as string[] },
  workOnly: {
    compared: 0,
    workDiffers: 0,
    workEqual: 0,
    totalBefore: 0,
    totalAfter: 0,
    otherDifferences: [] as string[],
    predictionMismatches: [] as string[],
    workIncreased: [] as string[],
    predictionAbsent: [] as string[],
  },
  depth: {
    compared: 0,
    changedFromBefore: 0,
    selfCheckCompared: 0,
    selfCheckDifferences: [] as string[],
    differences: [] as string[],
  },
  budget: [] as string[],
  budgetClosedForm: [] as string[],
  oracleAfterSame: { compared: 0, differences: [] as string[] },
  nativeVsWasm: {
    before: [] as string[],
    after: [] as string[],
    compared: 0,
  },
  noProbe: [] as string[],
};

for (const name of Object.keys(before)) {
  for (const version of ["v1", "v2"]) {
    for (const path of paths) {
      const label = `${name} ${version} ${path}`;
      const b = before[name]?.[version]?.[path];
      const a = after[name]?.[version]?.[path];
      const o = oracle[name]?.[version]?.[path];
      const oa = oracleAfter[name]?.[version]?.[path];
      if (version === "v1" && !b && !a && !o && !oa) continue;
      assert.ok(b && a && o && oa, `cell ${label}`);
      report.cells++;
      if (b.compileText !== null || a.compileText !== null) {
        report.compileFailureCells++;
        for (const other of [a, o, oa])
          if (other.compileText !== b.compileText)
            report.compileTextDifferences.push(label);
        continue;
      }
      if (b.ir !== a.ir) report.irDifferences.push(label);
      if (b.programWire !== a.programWire)
        report.programWireDifferences.push(label);
      if (version === "v1") {
        report.v1.compared++;
        for (const [side, cell] of [
          ["after", a],
          ["oracle", o],
          ["oracle-after", oa],
        ] as const)
          if (cell.wire !== b.wire)
            report.v1.differences.push(`${label} ${side}`);
        continue;
      }
      const probe = o.probe;
      if (probe === null) {
        report.noProbe.push(label);
        continue;
      }
      const depth = probe.hits256 + probe.hits128 > 0;
      if (depth) {
        report.depth.compared++;
        report.depth.selfCheckCompared++;
        if (
          o.publishedText === null ||
          o.publishedText === "null" ||
          o.publishedWire !== b.wire
        )
          report.depth.selfCheckDifferences.push(label);
        const expectedWire =
          oa.publishedText === null || oa.publishedText === "null"
            ? oa.wire
            : oa.publishedWire;
        if (expectedWire === null || a.wire !== expectedWire)
          report.depth.differences.push(label);
        if (a.wire !== b.wire) report.depth.changedFromBefore++;
        continue;
      }
      if (probe.budgetExhausted) {
        const named = /^layers (V[1-4]) (\d+)$/.exec(name);
        const line = `${label} before=${JSON.stringify(b.summary)} after=${JSON.stringify(a.summary)}`;
        if (named?.[1] !== undefined && named[2] !== undefined) {
          const expected = closedWork(named[1] as Family, Number(named[2]));
          const bound = 1_000_000;
          const ok =
            expected > bound
              ? a.summary?.status === "bounded" && a.summary.work === bound
              : a.summary?.status === "complete" && a.summary.work === expected;
          report.budgetClosedForm.push(
            `${ok ? "ok" : "MISMATCH"} ${line} expected work ${expected}`,
          );
        } else report.budget.push(line);
        continue;
      }
      report.oracleFaithful.compared++;
      if (o.wire !== b.wire) report.oracleFaithful.differences.push(label);
      report.workOnly.compared++;
      if (a.wireNoWork !== b.wireNoWork)
        report.workOnly.otherDifferences.push(label);
      const beforeWork = b.summary?.work;
      const afterWork = a.summary?.work;
      if (beforeWork !== undefined && afterWork !== undefined) {
        report.workOnly.totalBefore += beforeWork;
        report.workOnly.totalAfter += afterWork;
        if (beforeWork === afterWork) report.workOnly.workEqual++;
        else report.workOnly.workDiffers++;
        if (afterWork > beforeWork) report.workOnly.workIncreased.push(label);
        if (probe.predictedWork === null)
          report.workOnly.predictionAbsent.push(label);
        else if (probe.predictedWork !== afterWork)
          report.workOnly.predictionMismatches.push(
            `${label} predicted=${probe.predictedWork} after=${afterWork}`,
          );
      }
    }
  }
  for (const version of ["v1", "v2"])
    for (const frontend of ["ts", "rust"]) {
      for (const [side, cells, bucket] of [
        ["before", before, report.nativeVsWasm.before],
        ["after", after, report.nativeVsWasm.after],
      ] as const) {
        const native = cells[name]?.[version]?.[`${frontend}-native`];
        const wasm = cells[name]?.[version]?.[`${frontend}-wasm`];
        if (!native || !wasm) continue;
        if (side === "before") report.nativeVsWasm.compared++;
        if (
          native.wire !== wasm.wire ||
          native.compileText !== wasm.compileText
        )
          bucket.push(`${name} ${version} ${frontend}`);
      }
    }
  for (const version of ["v1", "v2"])
    for (const path of paths) {
      const a = after[name]?.[version]?.[path];
      const oa = oracleAfter[name]?.[version]?.[path];
      if (!a || !oa || a.compileText !== null) continue;
      const probe = oa.probe;
      if (probe !== null && probe.hits256 + probe.hits128 === 0) {
        report.oracleAfterSame.compared++;
        if (oa.wire !== a.wire)
          report.oracleAfterSame.differences.push(`${name} ${version} ${path}`);
      }
    }
}
writeFileSync(output, `${JSON.stringify(report, null, 1)}\n`, { flag: "wx" });
const summary = (value: unknown): unknown =>
  isRecord(value)
    ? Object.fromEntries(
        Object.entries(value).map(([key, entry]) => [
          key,
          Array.isArray(entry) ? `[${entry.length}]` : summary(entry),
        ]),
      )
    : value;
console.log(JSON.stringify(summary(report), null, 1));
