/** Summarize repeated runs of the blood_libs benchmark: VARIANT-ROUND.jsonl with VARIANT-ROUND.time beside it. */
import { readFileSync } from "node:fs";
import { join } from "node:path";

type Side = { samples_ns: number[]; statistics: { median_ns: number } };
type Row = {
  name: string;
  status: string;
  bytes: number;
  speedup: number;
  rust: Side;
  blood: Side;
};

const [directory, names = "ABCD", roundCount = "3"] = process.argv.slice(2);
if (!directory)
  throw new Error("usage: summarize.ts DIRECTORY [VARIANTS] [ROUNDS]");
const rounds = Array.from(
  { length: Number(roundCount) },
  (_, index) => index + 1,
);
const variants = [...names].map((id) => ({
  id,
  runs: rounds.map((round) =>
    readFileSync(join(directory, `${id}-${round}.jsonl`), "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as Row),
  ),
  times: rounds.map((round) =>
    readFileSync(join(directory, `${id}-${round}.time`), "utf8"),
  ),
}));

function quantile(values: number[], share: number): number {
  const sorted = values.toSorted((a, b) => a - b);
  const at = (sorted.length - 1) * share;
  const low = sorted[Math.floor(at)]!;
  return low + (sorted[Math.ceil(at)]! - low) * (at % 1);
}
const median = (values: number[]) => quantile(values, 0.5);
const shown = (values: number[]) =>
  [0.5, 0.05, 0.95]
    .map((share) => quantile(values, share).toFixed(3))
    .join(" / ");
const field = (text: string, pattern: RegExp) =>
  Number(pattern.exec(text)?.[1] ?? Number.NaN);

const first = variants[0]!.runs[0]!;
for (const { id, runs, times } of variants) {
  const same = runs.every(
    (rows) =>
      rows.length === first.length &&
      rows.every(
        (row, scene) =>
          row.status === "matched" &&
          row.name === first[scene]!.name &&
          row.bytes === first[scene]!.bytes,
      ),
  );
  if (!same)
    throw new Error(
      `${id}: a scene is missing, failed or has another output size`,
    );
  const seconds = times.map((text) => field(text, /([\d.]+) user/));
  const megabytes = times.map(
    (text) => field(text, /(\d+) +maximum resident/) / 2 ** 20,
  );
  console.log(
    `${id}: ${first.length} scenes matched, user ${seconds.join("/")} s, max RSS ${megabytes.map(Math.round).join("/")} MB`,
  );
  // The adapter before the fix stored averages, so its sample length is unknown.
  if (id === "A") continue;
  const samples = runs
    .flat()
    .flatMap((row) => [
      median(row.rust.samples_ns),
      median(row.blood.samples_ns),
    ]);
  const short =
    samples.filter((sample) => sample < 2_000_000).length / samples.length;
  console.log(
    `   sample median ${(median(samples) / 1e6).toFixed(2)} ms, ${(short * 100).toFixed(1)}% under 2 ms`,
  );
}

type Runs = (typeof variants)[number]["runs"];
const best = (runs: Runs, scene: number, side: "rust" | "blood") =>
  Math.min(...runs.map((rows) => rows[scene]![side].statistics.median_ns));
const speedup = (runs: Runs, scene: number) =>
  median(runs.map((rows) => rows[scene]!.speedup));
console.log("ratios over the scenes: median / 5% / 95%");
for (const [index, after] of variants.entries()) {
  for (const before of variants.slice(0, index)) {
    const ratios = (of: (runs: Runs, scene: number) => number) =>
      first.map((_, scene) => of(after.runs, scene) / of(before.runs, scene));
    const changes = ratios(speedup);
    console.log(
      `${after.id}/${before.id}: rust ${shown(ratios((runs, scene) => best(runs, scene, "rust")))}, ` +
        `blood ${shown(ratios((runs, scene) => best(runs, scene, "blood")))}, speedup ${shown(changes)}, ` +
        `${changes.filter((change) => change > 1.1 || change < 1 / 1.1).length} scenes over 10%`,
    );
  }
}
