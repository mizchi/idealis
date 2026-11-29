import assert from "node:assert/strict";
import type { ChainCase } from "../nesting-chains/cases.js";

export interface Overlaid {
  readonly rows: readonly ChainCase[];
  readonly reproduction: readonly ChainCase[];
  readonly excludedRustV2: ReadonlySet<string>;
}

export type CellKey = "ts-v1" | "ts-v2" | "rust-v1" | "rust-v2";

const allCells: readonly CellKey[] = ["ts-v1", "ts-v2", "rust-v1", "rust-v2"];

const unique = (
  names: readonly string[],
  what: string,
): ReadonlySet<string> => {
  const set = new Set(names);
  assert.equal(set.size, names.length, `${what} lists a name twice`);
  return set;
};

export const overlayCases = (
  recorded: readonly ChainCase[],
  replacements: readonly ChainCase[],
  reproductionOnly: readonly string[],
): Overlaid => {
  const replaced = unique(
    replacements.map((entry) => entry.name),
    "replacements",
  );
  const reproduced = unique(reproductionOnly, "reproduction-only");
  const known = new Set(recorded.map((entry) => entry.name));
  for (const name of replaced)
    assert.ok(known.has(name), `replacement ${name} has a recorded cell`);
  for (const name of reproduced) {
    assert.ok(known.has(name), `reproduction-only ${name} has a recorded cell`);
    assert.ok(!replaced.has(name), `${name} is replaced and reproduction-only`);
  }
  const rows = recorded.map(
    (entry) =>
      replacements.find((replacement) => replacement.name === entry.name) ??
      entry,
  );
  return {
    rows,
    reproduction: rows.filter((entry) => reproduced.has(entry.name)),
    excludedRustV2: reproduced,
  };
};

export const countedCells = (
  name: string,
  excludedRustV2: ReadonlySet<string>,
): readonly CellKey[] =>
  allCells.filter((cell) => cell !== "rust-v2" || !excludedRustV2.has(name));

export const countedCellTotal = (
  rows: readonly ChainCase[],
  excludedRustV2: ReadonlySet<string>,
): number =>
  rows.reduce(
    (sum, entry) => sum + countedCells(entry.name, excludedRustV2).length,
    0,
  );
