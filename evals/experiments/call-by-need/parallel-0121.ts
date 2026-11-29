import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { startNativeText } from "./native-text-0121.js";
import { parallelCell } from "./sources.js";

const [binary, output] = process.argv.slice(2);
assert.ok(binary && output, "usage: binary output");
const config = "INIT Init\nNEXT Next\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";
const r10b = {
  source: [
    "---- MODULE R10b ----",
    "EXTENDS Integers",
    "VARIABLE x",
    "Id(p) == p",
    "Twice(p) == p + p",
    "Init == x \\in 0..15",
    "Next == x' = Twice(Id(x)) - x",
    "Inv == TRUE",
    "====",
    "",
  ].join("\n"),
  config,
};
const cells = [
  { name: "R10b", input: r10b, workers: [2], budgets: [129, 100, 20000] },
  {
    name: "P",
    input: parallelCell.input,
    workers: [2, 8],
    budgets: [700, 1494, 1_100_000],
  },
];
const native = startNativeText(binary);
const request = async (command: unknown): Promise<string> =>
  native.requestText({ version: 1, request: command } as never);
const rows: unknown[] = [];
for (const cell of cells) {
  const compiled = JSON.parse(
    await request({
      kind: "compile-tla",
      source: cell.input.source,
      config: cell.input.config,
      irVersion: 2,
    }),
  );
  assert.equal(compiled.kind, "compiled");
  for (const workers of cell.workers)
    for (const maxWork of cell.budgets) {
      const results = new Map<string, number>();
      for (let sample = 0; sample < 20; sample++) {
        const reply = await request({
          kind: "check-safety-parallel",
          program: compiled.program,
          bounds: { maxDepth: 64, maxStates: 100000, maxWork },
          workers,
        });
        const parsed = JSON.parse(reply);
        const summary =
          parsed.kind === "safety"
            ? `${parsed.result.status}/${parsed.result.reason}/${parsed.result.states}/${parsed.result.generated}/${parsed.result.work}`
            : `${parsed.kind}:${parsed.code}:${parsed.message}`;
        results.set(summary, (results.get(summary) ?? 0) + 1);
      }
      rows.push({
        cell: cell.name,
        workers,
        maxWork,
        results: Object.fromEntries(results),
      });
      console.log(cell.name, workers, maxWork, JSON.stringify([...results]));
    }
}
await native.close();
writeFileSync(output, `${JSON.stringify(rows, null, 1)}\n`, { flag: "wx" });
