import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { layersV1, layersV2, layersV3, layersV4 } from "./sources.js";
import { cellLimitMs, sweepCell } from "./sweep-cell.js";

const families = {
  V1: layersV1,
  V2: layersV2,
  V3: layersV3,
  V4: layersV4,
} as const;

const budgetFlag = "--max-work=";
const limitFlag = "--cell-limit-ms=";
const [binary, output, family, limit, ...rest] = process.argv.slice(2);
assert.ok(
  binary && output && family && limit,
  `usage: binary output family ${budgetFlag}N [${limitFlag}N] sizes`,
);
assert.ok(limit.startsWith(budgetFlag), `maxWork flag ${limit}`);
assert.ok(family in families, `family ${family}`);
const maxWork = Number(limit.slice(budgetFlag.length));
assert.ok(
  Number.isInteger(maxWork) && maxWork >= 1 && maxWork <= 4294967295,
  `maxWork ${limit}`,
);
const limitArgument = rest.find((argument) => argument.startsWith(limitFlag));
const limitMs =
  limitArgument === undefined
    ? cellLimitMs
    : Number(limitArgument.slice(limitFlag.length));
assert.ok(Number.isInteger(limitMs) && limitMs >= 1, `cell limit ${limitMs}`);
const sizes = rest.filter((argument) => argument !== limitArgument).map(Number);
assert.ok(sizes.length > 0, "sizes");
const build = families[family as keyof typeof families];

mkdirSync(output, { recursive: true });
for (const size of sizes)
  writeFileSync(
    join(output, `${family}-${size}.json`),
    `${JSON.stringify(sweepCell(binary, build(size), maxWork, limitMs))}\n`,
    { flag: "wx" },
  );
