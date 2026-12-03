import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { checkModel } from "../packages/idealis/src/checker.js";
import type {
  CompactFiniteModel,
  FiniteModel,
} from "../packages/idealis/src/contracts.js";
import {
  checkFiniteHistory,
  compactFiniteModel,
  createFiniteModel,
  parseFiniteModel,
  stringifyFiniteModel,
} from "../packages/idealis/src/finite.js";
import {
  buildFiniteModelFixtures,
  type FiniteModelFixtures,
} from "../scripts/finite-model-fixtures.js";

const fixtureText = (name: string) =>
  readFile(`fixtures/finite-model/${name}`, "utf8");

export const registerFiniteArtifactContract = (
  test: (name: string, run: () => void | Promise<void>) => unknown,
): void => {
  test("finite model fixtures are reproduced byte for byte from their models", async () => {
    for (const [path, text] of Object.entries(await buildFiniteModelFixtures()))
      assert.equal(await readFile(path, "utf8"), text, path);
  });

  test("expanded and compact artifacts load to the same model and verdicts", async () => {
    const cases = JSON.parse(
      await fixtureText("cases.json"),
    ) as FiniteModelFixtures;
    assert.ok(cases.models.length >= 2);
    for (const entry of cases.models) {
      const expanded = parseFiniteModel(
        JSON.parse(await fixtureText(entry.expanded)),
      );
      const compact = parseFiniteModel(
        JSON.parse(await fixtureText(entry.compact)),
      );
      assert.deepEqual(compact, expanded, entry.name);
      assert.equal(expanded.states.length, entry.states);
      assert.equal(
        expanded.states.reduce((n, state) => n + state.transitions.length, 0),
        entry.edges,
      );
      const bounds = {
        maxDepth: entry.states,
        maxStates: Math.max(1, entry.states),
      };
      assert.deepEqual(
        checkModel(createFiniteModel(compact), bounds),
        checkModel(createFiniteModel(expanded), bounds),
      );
      for (const history of entry.histories) {
        const left = await checkFiniteHistory(
          createFiniteModel(expanded),
          history.trace,
        );
        const right = await checkFiniteHistory(
          createFiniteModel(compact),
          history.trace,
        );
        assert.deepEqual(right, left);
        assert.equal(left.status, history.status);
      }
      assert.ok(
        new Set(entry.histories.map((history) => history.status)).size >= 2,
        "histories cover more than one verdict",
      );
    }
  });

  test("compact encoding interns values, keeps order and round-trips", () => {
    const model: FiniteModel = {
      format: "modelt.finite-model",
      version: 1,
      name: "pair",
      initial: [{ key: "b", observation: { type: "int", value: "0" } }],
      states: [
        {
          key: "a",
          violations: ["x"],
          transitions: [
            {
              action: { type: "string", value: "go" },
              target: "b",
              observation: { type: "int", value: "0" },
            },
          ],
        },
        {
          key: "b",
          violations: [],
          transitions: [
            {
              action: { type: "string", value: "go" },
              target: "a",
              observation: { type: "int", value: "1" },
            },
            {
              action: { type: "string", value: "stop" },
              target: "b",
              observation: { type: "int", value: "0" },
            },
          ],
        },
      ],
    };
    const compact = compactFiniteModel(model);
    assert.deepEqual(compact, {
      format: "modelt.finite-model",
      version: 2,
      name: "pair",
      values: [
        { type: "int", value: "0" },
        { type: "string", value: "go" },
        { type: "int", value: "1" },
        { type: "string", value: "stop" },
      ],
      labels: ["x"],
      initial: [[1, 0]],
      states: [
        ["a", [0], [[1, 1, 0]]],
        [
          "b",
          [],
          [
            [1, 0, 2],
            [3, 1, 0],
          ],
        ],
      ],
    } satisfies CompactFiniteModel);
    assert.deepEqual(parseFiniteModel(compact), model);
    const text = stringifyFiniteModel(model, { encoding: "compact" });
    assert.deepEqual(JSON.parse(text), compact);
    assert.equal(
      text.split("\n").length,
      // header, labels, values open/close, initial, states open/close
      7 + compact.values.length + compact.states.length,
    );
    assert.deepEqual(JSON.parse(stringifyFiniteModel(model)), model);
    assert.deepEqual(
      JSON.parse(stringifyFiniteModel(model, { encoding: "expanded" })),
      model,
    );
  });

  test("compact artifacts reject malformed tables and references", () => {
    const valid: CompactFiniteModel = {
      format: "modelt.finite-model",
      version: 2,
      name: "one",
      values: [{ type: "int", value: "0" }],
      labels: ["bad"],
      initial: [[0, 0]],
      states: [["0", [0], [[0, 0, 0]]]],
    };
    assert.equal(parseFiniteModel(valid).states.length, 1);
    const invalid: unknown[] = [
      { ...valid, version: 3 },
      { ...valid, extra: true },
      { ...valid, values: undefined },
      { ...valid, initial: [[1, 0]] },
      { ...valid, initial: [[0, 1]] },
      { ...valid, initial: [[0]] },
      { ...valid, initial: [[0, 0, 0]] },
      { ...valid, initial: [[0.5, 0]] },
      { ...valid, initial: [[-1, 0]] },
      { ...valid, states: [["0", [1], [[0, 0, 0]]]] },
      { ...valid, states: [["0", [0], [[0, 1, 0]]]] },
      { ...valid, states: [["0", [0], [[1, 0, 0]]]] },
      { ...valid, states: [["0", [0], [[0, 0]]]] },
      { ...valid, states: [["0", [0]]] },
      { ...valid, states: [[0, [0], []]] },
      {
        ...valid,
        states: [
          ["0", [], []],
          ["0", [], []],
        ],
      },
      { ...valid, values: [{ type: "int", value: "x" }] },
      { ...valid, labels: [1] },
      // v1 fields under the compact version number
      {
        format: "modelt.finite-model",
        version: 2,
        name: "one",
        initial: [{ key: "0", observation: { type: "int", value: "0" } }],
        states: [{ key: "0", violations: [], transitions: [] }],
      },
    ];
    for (const value of invalid)
      assert.throws(() => parseFiniteModel(value), JSON.stringify(value));
  });
};
