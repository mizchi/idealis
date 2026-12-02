import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  type ClosedShape,
  closedCells,
  closedShapes,
  closedSubject,
  closedTwin,
} from "./sources.js";

const [probe, wasm, work, output] = process.argv.slice(2);
assert.ok(
  probe && wasm && work && output,
  "usage: go-0141.js <go-probe> <core.wasm> <work dir> <out.json>",
);
mkdirSync(work, { recursive: true });

const roles = [
  ["subject", closedSubject],
  ["twin", closedTwin],
] as const;

interface Request {
  readonly shape: ClosedShape;
  readonly count: number;
  readonly role: (typeof roles)[number][0];
  readonly file: string;
}

const requests: Request[] = [];
for (const cell of closedCells)
  for (const count of cell.counts)
    for (const [role, constant] of roles) {
      const file = `${cell.shape}-${String(count).padStart(3, "0")}-${role}.json`;
      const input = closedShapes[cell.shape](constant, count);
      writeFileSync(
        join(work, file),
        JSON.stringify({
          version: 1,
          request: {
            kind: "check-tla",
            source: input.source,
            config: input.config,
            bounds: { maxDepth: 100, maxStates: 1000, maxWork: 1_000_000 },
            irVersion: 2,
          },
        }),
        { flag: "w" },
      );
      requests.push({ shape: cell.shape, count, role, file });
    }

const result = spawnSync(
  probe,
  [wasm, ...requests.map((request) => join(work, request.file))],
  { encoding: "utf8", timeout: 120_000, maxBuffer: 1 << 26 },
);
assert.equal(
  result.status,
  0,
  `go probe exit ${result.status}: ${result.stderr}`,
);
const lines = result.stdout.trim().split("\n");
assert.equal(lines.length, requests.length, result.stdout);

const completed = (line: string, file: string): number => {
  const match = new RegExp(
    `^${file.replace(/\./g, "\\.")} complete \\d+ \\d+ (\\d+)$`,
  ).exec(line);
  const captured = match?.[1];
  assert.ok(captured !== undefined, `${file}: ${line}`);
  return Number(captured);
};

const rows = closedCells.map((cell) => {
  const differences = cell.counts.map((count) => {
    const workOf = (role: Request["role"]): number => {
      const index = requests.findIndex(
        (request) =>
          request.shape === cell.shape &&
          request.count === count &&
          request.role === role,
      );
      return completed(lines[index] ?? "", requests[index]?.file ?? "");
    };
    return { count, subject: workOf("subject"), twin: workOf("twin") };
  });
  const [first] = differences;
  const constant =
    first !== undefined &&
    first.subject > first.twin &&
    differences.every(
      ({ subject, twin }) => subject - twin === first.subject - first.twin,
    );
  return { shape: cell.shape, differences, constant };
});

writeFileSync(output, `${JSON.stringify(rows, null, 1)}\n`, { flag: "wx" });
for (const row of rows)
  console.log(
    row.shape,
    row.differences
      .map(({ count, subject, twin }) => `${count}:${subject - twin}`)
      .join(" "),
    row.constant ? "ok" : "NOT CONSTANT",
  );
assert.ok(
  rows.every((row) => row.constant),
  "a closed constant is evaluated more than once on the Go path",
);
