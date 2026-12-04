// Measures the Go adapter's core costs (evals/plans/go-core.md) and saves a run.
// Usage: node dist/evals/experiments/go-core/run.js <new run directory>
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, readdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  type ColdRow,
  type Raw,
  type SecondRow,
  type WarmOutput,
  summarize,
} from "./summary.js";

export const paths = {
  wasm: "crates/idealis-core/target/wasm32-unknown-unknown/release/idealis_core.wasm",
  native: "crates/idealis-core/target/release/idealis-core",
  specs: "crates/idealis-cli/tests/specs/stdio-driver",
  bench: "evals/experiments/go-core/bench",
  bin: ".artifacts/go-core",
};

const sourceDirs = [
  "evals/experiments/go-core/bench",
  "adapters/go",
  "adapters/go/testkit",
];

async function sha256(path: string) {
  return createHash("sha256")
    .update(await readFile(path))
    .digest("hex");
}

export async function digests() {
  const files: Record<string, string> = {};
  for (const dir of sourceDirs) {
    for (const name of (await readdir(dir)).sort()) {
      if (/\.(go|mod|sum)$/.test(name)) {
        files[join(dir, name)] = await sha256(join(dir, name));
      }
    }
  }
  files[join(paths.specs, "counter.json")] = await sha256(
    join(paths.specs, "counter.json"),
  );
  return {
    files,
    wasm: await sha256(paths.wasm),
    native: await sha256(paths.native),
  };
}

export function buildBench(race: boolean) {
  const output = join(process.cwd(), paths.bin, race ? "bench-race" : "bench");
  execFileSync("go", ["build", ...(race ? ["-race"] : []), "-o", output, "."], {
    cwd: paths.bench,
    stdio: ["ignore", "inherit", "inherit"],
  });
  return output;
}

export function bench(binary: string, args: string[]) {
  return JSON.parse(
    execFileSync(binary, args, {
      encoding: "utf8",
      maxBuffer: 64 << 20,
      stdio: ["ignore", "pipe", "inherit"],
    }),
  ) as unknown;
}

export function warmArgs(extra: string[]) {
  return [
    "warm",
    "-wasm",
    paths.wasm,
    "-native",
    paths.native,
    "-specs",
    paths.specs,
    ...extra,
  ];
}

async function measure(): Promise<Raw> {
  const binaries = { normal: buildBench(false), race: buildBench(true) };
  const cold: ColdRow[] = [];
  const second: Raw["second"] = [];
  for (const build of ["normal", "race"] as const) {
    const binary = binaries[build];
    const count = build === "race" ? 3 : 5;
    const warmDir = await mkdtemp(join(tmpdir(), "go-core-cache-"));
    bench(binary, ["cold", paths.wasm, "dir", warmDir]); // fills the cache, untimed
    for (let sample = 0; sample < count; sample++) {
      for (const cache of ["none", "dir-empty", "dir-warm"] as const) {
        const args =
          cache === "none"
            ? ["cold", paths.wasm, "none"]
            : [
                "cold",
                paths.wasm,
                "dir",
                cache === "dir-warm"
                  ? warmDir
                  : await mkdtemp(join(tmpdir(), "go-core-empty-")),
              ];
        const output = bench(binary, args) as {
          phases: Record<string, number>;
        };
        cold.push({ build, cache, sample, phases: output.phases });
        console.error(`cold ${build} ${cache} #${sample}`);
      }
    }
    const rows = (
      bench(binary, ["second", paths.wasm]) as { rows: SecondRow[] }
    ).rows;
    second.push({ build, rows });
  }
  console.error("warm normal");
  const warm = bench(binaries.normal, warmArgs([])) as WarmOutput;
  console.error("warm race");
  const warmRace = bench(
    binaries.race,
    warmArgs([
      "-only",
      "shared",
      "-workloads",
      "counter-walks,ring-walks",
      "-samples",
      "5",
      "-warmup",
      "1",
      "-fixed",
      "100",
    ]),
  ) as WarmOutput;
  return { cold, second, warm, warmRace };
}

function environment() {
  const run = (command: string, args: string[]) =>
    execFileSync(command, args, { encoding: "utf8" }).trim();
  return {
    platform: process.platform,
    arch: process.arch,
    os: run("uname", ["-srm"]),
    cpu:
      process.platform === "darwin"
        ? run("sysctl", ["-n", "machdep.cpu.brand_string"])
        : "",
    go: run("go", ["version"]),
    node: process.version,
  };
}

async function main() {
  const output = process.argv[2];
  if (!output) throw new Error("usage: run.js <new run directory>");
  if (existsSync(output))
    throw new Error(`${output} exists; runs are not overwritten`);
  const before = await digests();
  const raw = await measure();
  const after = await digests();
  if (JSON.stringify(before) !== JSON.stringify(after))
    throw new Error("sources or binaries changed during the measurement");
  const summary = summarize(raw);
  await mkdir(output, { recursive: true });
  await writeFile(
    join(output, "run.json"),
    `${JSON.stringify({ plan: "evals/plans/go-core.md", environment: environment(), digests: before, raw }, null, 1)}\n`,
  );
  await writeFile(
    join(output, "summary.json"),
    `${JSON.stringify(summary, null, 2)}\n`,
  );
  console.log(JSON.stringify(summary, null, 2));
}

if (import.meta.url === `file://${process.argv[1]}`) await main();
