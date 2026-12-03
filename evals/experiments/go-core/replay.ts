import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
// Replays a saved go-core run: hashes, verdicts and the summary from raw samples.
// Usage: node dist/evals/experiments/go-core/replay.js <run> <new output directory>
import { isDeepStrictEqual } from "node:util";
import { bench, buildBench, digests, warmArgs } from "./run.js";
import { type Raw, type WarmOutput, summarize } from "./summary.js";

async function main() {
  const [run, output] = process.argv.slice(2);
  if (!run || !output) throw new Error("usage: replay.js <run> <output>");
  if (existsSync(output))
    throw new Error(`${output} exists; replays are not overwritten`);
  const saved = JSON.parse(await readFile(join(run, "run.json"), "utf8")) as {
    digests: Awaited<ReturnType<typeof digests>>;
    raw: Raw;
  };
  const savedSummary = JSON.parse(
    await readFile(join(run, "summary.json"), "utf8"),
  ) as unknown;
  const problems: string[] = [];
  const notes: string[] = [];
  const current = await digests();
  for (const [name, hash] of Object.entries({
    ...saved.digests.files,
    wasm: saved.digests.wasm,
    native: saved.digests.native,
  })) {
    const now =
      name === "wasm" || name === "native"
        ? current[name]
        : current.files[name];
    if (now === hash) continue;
    // The adapter may change after a run; its verdicts are re-executed below instead.
    if (name.startsWith("adapters/go/"))
      notes.push(`adapter changed since the run: ${name}`);
    else problems.push(`digest changed: ${name}`);
  }
  // Statistics are recomputed from raw samples, never copied from the summary.
  const recomputed = JSON.parse(
    JSON.stringify(summarize(saved.raw)),
  ) as unknown;
  if (!isDeepStrictEqual(recomputed, savedSummary))
    problems.push("summary differs from the one recomputed from raw samples");
  // Verdicts are re-executed: every strategy's full results must hash the same.
  const verdicts = bench(
    buildBench(false),
    warmArgs(["-samples", "1", "-warmup", "0", "-fixed", "1"]),
  ) as WarmOutput;
  for (const workload of saved.raw.warm.workloads) {
    const again = verdicts.workloads.find((row) => row.name === workload.name);
    if (!again) {
      problems.push(`missing workload ${workload.name}`);
      continue;
    }
    if (!isDeepStrictEqual(again.digests, workload.digests))
      problems.push(`verdict digests changed: ${workload.name}`);
    if (!isDeepStrictEqual(again.statuses, workload.statuses))
      problems.push(`statuses changed: ${workload.name}`);
  }
  await mkdir(output, { recursive: true });
  await writeFile(
    join(output, "replay.json"),
    `${JSON.stringify({ run, problems, notes, workloads: verdicts.workloads }, null, 2)}\n`,
  );
  if (problems.length > 0) {
    console.error(problems.join("\n"));
    process.exit(1);
  }
  console.log(`replayed ${run}: digests, summary and verdicts match`);
}

await main();
