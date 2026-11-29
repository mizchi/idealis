import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { isRecord } from "../../../packages/idealis/src/trace.js";
import type { PathCell } from "../call-depth/paths-0120.js";

type Sides = Record<string, Record<string, Record<string, PathCell>>>;

const fields = [
  "outcome",
  "code",
  "summary",
  "raw",
  "wire",
  "publishedWire",
  "programWire",
  "compileText",
  "ir",
  "irNormalized",
] as const;

type Field = (typeof fields)[number];

interface Difference {
  readonly name: string;
  readonly ir: string;
  readonly path: string;
  readonly field: Field;
  readonly before: unknown;
  readonly after: unknown;
}

const read = async (path: string): Promise<Sides> => {
  const parsed: unknown = JSON.parse(await readFile(path, "utf8"));
  assert.ok(isRecord(parsed) && isRecord(parsed.cases));
  return parsed.cases as Sides;
};

const [beforePath, afterPath, outputPath] = process.argv.slice(2);
assert.ok(
  beforePath && afterPath && outputPath,
  "usage: compare-paths.js <before.json> <after.json> <out.json>",
);
const before = await read(beforePath);
const after = await read(afterPath);
const names = Object.keys(before).sort();
assert.deepEqual(Object.keys(after).sort(), names, "different case sets");

assert.ok(names.length > 0, "no cases");
const differences: Difference[] = [];
const compared: Record<Field, number> = Object.fromEntries(
  fields.map((field) => [field, 0]),
) as Record<Field, number>;
const present: Record<Field, number> = { ...compared };
let cells = 0;
for (const name of names) {
  const left = before[name];
  const right = after[name];
  assert.ok(left && right);
  assert.deepEqual(Object.keys(left).sort(), Object.keys(right).sort());
  for (const ir of Object.keys(left).sort()) {
    const leftPaths: Record<string, PathCell> | undefined = left[ir];
    const rightPaths: Record<string, PathCell> | undefined = right[ir];
    assert.ok(leftPaths && rightPaths);
    assert.deepEqual(
      Object.keys(leftPaths).sort(),
      Object.keys(rightPaths).sort(),
    );
    for (const path of Object.keys(leftPaths).sort()) {
      const leftCell: PathCell | undefined = leftPaths[path];
      const rightCell: PathCell | undefined = rightPaths[path];
      assert.ok(leftCell && rightCell);
      cells += 1;
      for (const field of fields) {
        compared[field] += 1;
        if (leftCell[field] !== null) present[field] += 1;
        if (
          JSON.stringify(leftCell[field]) !== JSON.stringify(rightCell[field])
        )
          differences.push({
            name,
            ir,
            path,
            field,
            before: leftCell[field],
            after: rightCell[field],
          });
      }
    }
  }
}

assert.ok(cells > 0, "no cells");
const result = {
  cases: names.length,
  cells,
  compared,
  presentInBefore: present,
  differences: differences.length,
  firstDifferences: differences.slice(0, 20),
};
await writeFile(outputPath, `${JSON.stringify(result, null, 1)}\n`, {
  flag: "wx",
});
console.log(
  `cases ${names.length}, cells ${cells}, differences ${differences.length}`,
);
if (differences.length > 0) process.exitCode = 1;
