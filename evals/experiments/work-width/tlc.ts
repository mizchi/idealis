import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

interface Case {
  readonly name: string;
  readonly module: "WorkBudget" | "WorkBudgetNext";
  readonly config: string;
  readonly distinct: number;
  readonly generated: number;
  readonly depth: number;
}

const cases: readonly Case[] = [
  {
    name: "WorkBudget-150-1300",
    module: "WorkBudget",
    config: "WorkBudget_150_1300.cfg",
    distinct: 3_442_951,
    generated: 10_260_451,
    depth: 451,
  },
  {
    name: "WorkBudget-10-50",
    module: "WorkBudget",
    config: "WorkBudget_10_50.cfg",
    distinct: 1_331,
    generated: 3_631,
    depth: 31,
  },
  {
    name: "WorkBudgetNext-10-50",
    module: "WorkBudgetNext",
    config: "WorkBudgetNext_10_50.cfg",
    distinct: 1_331,
    generated: 3_631,
    depth: 31,
  },
];

const sha256 = (value: string | Buffer): string =>
  createHash("sha256").update(value).digest("hex");

const [output, java, jar] = process.argv.slice(2);
assert.ok(
  output && java && jar,
  "usage: tlc.js <out dir> <java> <tla2tools.jar>",
);
const fixtures = "fixtures/work-width";
mkdirSync(output);
const results = [];
let failed = false;
for (const entry of cases) {
  const directory = join(output, entry.name);
  mkdirSync(join(directory, "states"), { recursive: true });
  mkdirSync(join(directory, "scratch"));
  const source = readFileSync(join(fixtures, `${entry.module}.tla`), "utf8");
  const config = readFileSync(join(fixtures, entry.config), "utf8");
  writeFileSync(join(directory, `${entry.module}.tla`), source, { flag: "wx" });
  writeFileSync(join(directory, `${entry.module}.cfg`), config, { flag: "wx" });
  const started = Date.now();
  const run = spawnSync(
    java,
    [
      "-Xmx3g",
      "-Xss8m",
      "-XX:+UseParallelGC",
      `-Djava.io.tmpdir=${join(directory, "scratch")}`,
      "-cp",
      jar,
      "tlc2.TLC",
      "-workers",
      "1",
      "-nowarning",
      "-metadir",
      join(directory, "states"),
      "-config",
      `${entry.module}.cfg`,
      `${entry.module}.tla`,
    ],
    {
      cwd: directory,
      encoding: "utf8",
      maxBuffer: 1 << 26,
      timeout: 1_800_000,
    },
  );
  const log = `${run.stdout ?? ""}${run.stderr ?? ""}`;
  writeFileSync(join(directory, "tlc.log"), log, { flag: "wx" });
  const counts = /(\d+) states generated, (\d+) distinct states found/.exec(
    log,
  );
  const depth = /depth of the complete state graph search is (\d+)/.exec(log);
  const complete = /Model checking completed\. No error has been found/.test(
    log,
  );
  const observed = {
    complete,
    generated: counts ? Number(counts[1]) : null,
    distinct: counts ? Number(counts[2]) : null,
    depth: depth ? Number(depth[1]) : null,
  };
  const matches =
    run.status === 0 &&
    complete &&
    observed.generated === entry.generated &&
    observed.distinct === entry.distinct &&
    observed.depth === entry.depth;
  if (!matches) failed = true;
  results.push({
    name: entry.name,
    sourceSha256: sha256(source),
    configSha256: sha256(config),
    expected: {
      distinct: entry.distinct,
      generated: entry.generated,
      depth: entry.depth,
    },
    observed,
    exit: run.status,
    milliseconds: Date.now() - started,
    logSha256: sha256(log),
    matches,
  });
  console.log(entry.name, JSON.stringify(observed), matches);
}
writeFileSync(
  join(output, "results.json"),
  `${JSON.stringify({ jarSha256: sha256(readFileSync(jar)), workers: 1, results }, null, 1)}\n`,
  { flag: "wx" },
);
if (failed) process.exitCode = 1;
