import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import {
  correctedCases,
  derivedChainWork,
  type Probe,
} from "../../evals/experiments/call-by-need/expectations-0121.js";
import {
  countedCells,
  countedCellTotal,
  overlayCases,
} from "../../evals/experiments/call-by-need/overlay-0121.js";
import {
  boundaryCells,
  closedWork,
  exhaustionCells,
  layerCells,
  refusalCells,
  sharingCells,
} from "../../evals/experiments/call-by-need/sources.js";
import type { ChainCase } from "../../evals/experiments/nesting-chains/cases.js";
import type {
  Expectation,
  Outcome,
} from "../../evals/experiments/nesting-chains/outcome.js";

const result = (work: number): Outcome => ({
  stage: "result",
  status: "complete",
  states: 6,
  generated: 7,
  work,
});
const refused: Outcome = { stage: "check", message: "refused" };
const expectation = (v2: Outcome): Expectation => ({
  ts: { v1: refused, v2: refused },
  rust: { v1: refused, v2 },
});
const entry = (name: string, v2: Outcome): ChainCase => ({
  name,
  group: "position-0075",
  source: "",
  config: "",
  equivalent: null,
  semantic: null,
  expect: expectation(v2),
});
const quiet: Probe = { hits256: 0, hits128: 0, budgetExhausted: false };
const refusal: Probe = { hits256: 0, hits128: 5, budgetExhausted: false };
const exhausted: Probe = { hits256: 0, hits128: 0, budgetExhausted: true };

test("a work-only cell takes the formula value, not the before value", () => {
  const name = "recursive-plain-from-3";
  const { cases } = correctedCases(
    [entry(name, result(110))],
    { [name]: expectation(result(110)) },
    {},
    { [name]: quiet },
  );
  assert.deepEqual(cases[0]?.expect.rust.v2, result(92));
  assert.equal(derivedChainWork("recursive-if-54-from-30"), 578);
  assert.equal(derivedChainWork("recursive-plain-from-60"), 1118);
});

test("a work-only cell without a derivation is refused", () => {
  const name = "unknown-cell";
  assert.throws(() =>
    correctedCases(
      [entry(name, result(10))],
      { [name]: expectation(result(10)) },
      {},
      { [name]: quiet },
    ),
  );
});

test("a depth refusal takes the published value of the after oracle", () => {
  const name = "recursive-plain-from-40";
  const { cases } = correctedCases(
    [entry(name, refused)],
    { [name]: expectation(refused) },
    { [name]: expectation(result(758)) },
    { [name]: refusal },
  );
  assert.deepEqual(cases[0]?.expect.rust.v2, result(758));
});

test("an exhausted-budget cell without a pre-derived value is reproduction only", () => {
  const name = "budget-cell";
  const oracleAfter = { [name]: expectation(result(1)) };
  const open = correctedCases(
    [entry(name, refused)],
    { [name]: expectation(refused) },
    oracleAfter,
    { [name]: exhausted },
  );
  assert.deepEqual(open.cases, []);
  assert.deepEqual(open.reproductionOnly, [name]);
  const closed = correctedCases(
    [entry(name, refused)],
    { [name]: expectation(refused) },
    oracleAfter,
    { [name]: exhausted },
    { [name]: result(77) },
  );
  assert.deepEqual(closed.cases[0]?.expect.rust.v2, result(77));
  assert.deepEqual(closed.reproductionOnly, []);
});

test("a reproduction-only cell is listed and never takes its old golden", () => {
  const name = "recursive-plain-from-3";
  const recorded = [entry(name, result(110)), entry("other", result(5))];
  const corrected = correctedCases(
    recorded,
    { [name]: expectation(result(110)), other: expectation(result(5)) },
    {},
    { [name]: exhausted, other: exhausted },
    { other: result(4) },
  );
  assert.deepEqual(corrected.reproductionOnly, [name]);
  const overlaid = overlayCases(
    recorded,
    corrected.cases,
    corrected.reproductionOnly,
  );
  assert.deepEqual(
    overlaid.rows.map((row) => row.name),
    [name, "other"],
  );
  assert.deepEqual(overlaid.rows[0]?.expect, recorded[0]?.expect);
  assert.deepEqual(overlaid.rows[1]?.expect.rust.v2, result(4));
  assert.deepEqual(
    overlaid.reproduction.map((listed) => listed.name),
    [name],
  );
  assert.deepEqual(countedCells(name, overlaid.excludedRustV2), [
    "ts-v1",
    "ts-v2",
    "rust-v1",
  ]);
  assert.equal(countedCells("other", overlaid.excludedRustV2).length, 4);
});

test("the two from-3 chain cells lose only their Rust v2 cell and the count follows", async () => {
  const recorded = JSON.parse(
    await readFile("fixtures/nesting-chains/cases-0075.json", "utf8"),
  ) as readonly ChainCase[];
  const listed = ["recursive-plain-from-3", "recursive-if-54-from-3"];
  const none = overlayCases(recorded, [], []);
  const some = overlayCases(recorded, [], listed);
  assert.deepEqual(
    some.rows.map((row) => row.name),
    recorded.map((row) => row.name),
  );
  assert.deepEqual(
    some.reproduction.map((row) => row.name).sort(),
    [...listed].sort(),
  );
  assert.equal(
    countedCellTotal(none.rows, none.excludedRustV2),
    4 * recorded.length,
  );
  assert.equal(
    countedCellTotal(some.rows, some.excludedRustV2),
    4 * recorded.length - listed.length,
  );
  for (const row of some.rows) {
    const cells = countedCells(row.name, some.excludedRustV2);
    assert.ok(cells.includes("ts-v1") && cells.includes("ts-v2"), row.name);
    assert.ok(cells.includes("rust-v1"), row.name);
    assert.equal(
      cells.includes("rust-v2"),
      !listed.includes(row.name),
      row.name,
    );
  }
  for (const name of listed) {
    const row = some.rows.find((candidate) => candidate.name === name);
    const original = recorded.find((candidate) => candidate.name === name);
    assert.deepEqual(row?.expect.ts, original?.expect.ts);
    assert.deepEqual(row?.expect.rust.v1, original?.expect.rust.v1);
  }
});

test("the overlay refuses inconsistent replacement and reproduction lists", () => {
  const recorded = [entry("a", result(1)), entry("b", result(2))];
  const replacement = [entry("a", result(3))];
  assert.throws(() => overlayCases(recorded, replacement, ["a"]));
  assert.throws(() => overlayCases(recorded, [], ["missing"]));
  assert.throws(() =>
    overlayCases(recorded, [entry("missing", result(1))], []),
  );
  assert.throws(() => overlayCases(recorded, [], ["b", "b"]));
  assert.throws(() =>
    overlayCases(recorded, [entry("a", result(3)), entry("a", result(4))], []),
  );
  const ok = overlayCases(recorded, replacement, ["b"]);
  assert.deepEqual(
    ok.rows.map((row) => row.name),
    ["a", "b"],
  );
  assert.deepEqual([...ok.excludedRustV2], ["b"]);
});

test("the stored reproduction-only list names no corrected cell", async () => {
  const read = async (path: string): Promise<unknown> =>
    JSON.parse(await readFile(path, "utf8"));
  const listed = (await read(
    "fixtures/call-by-need/reproduction-only-0121.json",
  )) as readonly string[];
  const corrected = (await read(
    "fixtures/call-by-need/cases-0121.json",
  )) as readonly ChainCase[];
  assert.ok(Array.isArray(listed));
  assert.deepEqual(
    listed.filter((name) => corrected.some((entry) => entry.name === name)),
    [],
  );
});

test("every four-path work cell follows the closed form of its family", () => {
  for (const cell of [...layerCells, ...boundaryCells])
    assert.equal(
      cell.work,
      closedWork(cell.family, cell.levels),
      `${cell.label}`,
    );
});

test("the four-path cells reach the nesting boundary of every family", () => {
  const largest = (family: string): number =>
    Math.max(
      ...[...layerCells, ...boundaryCells]
        .filter((cell) => cell.family === family)
        .map((cell) => cell.levels),
    );
  assert.deepEqual(["V1", "V2", "V3", "V4"].map(largest), [84, 41, 22, 25]);
  assert.deepEqual(
    exhaustionCells.map((cell) => cell.label),
    ["V3 35", "V3 36"],
  );
  assert.deepEqual(
    refusalCells.map((cell) => cell.label),
    ["V1 85", "V3 37", "V2 42", "V4 26"],
  );
});

test("the closed forms are the plan's candidate 1 formulas", () => {
  assert.deepEqual(
    [1, 2, 6, 10, 14, 18, 22].map((levels) => closedWork("V3", levels)),
    [8, 12, 132, 2052, 32772, 524292, 8388612],
  );
  assert.deepEqual(
    [1, 2, 3, 4, 5, 6].map((levels) => closedWork("V4", levels)),
    [152, 289, 426, 563, 700, 837],
  );
  assert.deepEqual(
    [10, 84].map((levels) => closedWork("V1", levels)),
    [37, 259],
  );
  assert.deepEqual(
    [1, 11].map((levels) => closedWork("V2", levels)),
    [32, 202],
  );
  assert.deepEqual(
    sharingCells.map(([depth, work]) => [depth, work]),
    [0, 1, 2, 3, 8, 60].map((depth) => [
      depth,
      depth === 60 ? null : 2 ** (depth + 2) + 4,
    ]),
  );
});
